mod stubs;

use stubs::{AppOut, Bus, Recorder, Serial, Shell};
use u20::wire::{self, Msg};
use u20::*;

const APP: u32 = 2;
const SHELL: u32 = 1;

fn action(id: &str, title: &str, options: u32) -> Action {
    Action {
        id: id.into(),
        title: title.into(),
        options,
    }
}

fn water() -> Category {
    Category {
        id: "water".into(),
        actions: vec![
            action("drink", "Drink", action_opt::FOREGROUND),
            action("snooze", "Later", 0),
        ],
        options: 0,
    }
}

fn req(id: &str, cat: &str, trigger: Trigger) -> Request {
    Request {
        id: id.into(),
        content: Content {
            title: format!("T-{id}"),
            body: "Time for water".into(),
            category: cat.into(),
            sound: true,
            ..Content::default()
        },
        trigger,
    }
}

fn after(ms: u64) -> Trigger {
    Trigger::interval(ms, false).unwrap()
}

/// App in the background with the water category and one delivered banner.
fn delivered_one(bus: &mut Bus, shell: &mut Shell, d: &mut Recorder) -> (Center, u64) {
    let mut c = Center::new(APP);
    c.set_foreground(false);
    c.set_categories(vec![water()]).unwrap();
    c.add(req("a", "water", after(1000)), 0).unwrap();
    assert_eq!(c.tick(1000, d, &mut AppOut(bus)), 1);
    shell.sync(bus);
    let key = shell.find("T-a").unwrap().key;
    (c, key)
}

fn reply(c: &mut Center, bus: &mut Bus, d: &mut Recorder) -> Result<Handled, Error> {
    let b = bus.take(wire::TO_APP).expect("shell reply");
    c.handle(&b, d)
}

#[test]
fn guest_flow_action_reaches_delegate() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let mut t0 = Serial::default();
    t0.line("T0 START 2");
    let mut c = Center::new(APP);
    assert_eq!(c.settings().status, AuthStatus::Authorized);
    let (ok, err) = c.request_authorization(auth::ALERT | auth::SOUND);
    assert!(ok && err.is_none());
    t0.data(APP, "auth granted=1\n");
    c.set_categories(vec![water()]).unwrap();
    c.set_foreground(false);
    c.add(req("hydrate", "water", after(5000)), 0).unwrap();
    assert_eq!(c.pending().len(), 1);

    assert_eq!(c.tick(4999, &mut d, &mut AppOut(&mut bus)), 0);
    shell.sync(&mut bus);
    assert!(shell.banners.is_empty());

    assert_eq!(c.tick(5000, &mut d, &mut AppOut(&mut bus)), 1);
    assert!(c.pending().is_empty());
    assert_eq!(c.delivered().len(), 1);
    assert_eq!(c.delivered()[0].date_ms, 5000);
    shell.sync(&mut bus);
    let b = shell.find("T-hydrate").unwrap().clone();
    assert_eq!(b.launch, APP);
    assert!(b.sound);
    let ids: Vec<&str> = b.actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["drink", "snooze"]);
    t0.data(SHELL, &Shell::describe(&b));

    shell.click(&mut bus, APP, b.key, Some("drink"));
    let h = reply(&mut c, &mut bus, &mut d).unwrap();
    assert_eq!(
        h,
        Handled::Responded {
            action: "drink".into(),
            foreground: true
        }
    );
    assert_eq!(d.got.len(), 1);
    assert_eq!(d.got[0].action, "drink");
    assert_eq!(d.got[0].notification.request.id, "hydrate");
    assert!(c.delivered().is_empty());
    assert!(
        d.asked.is_empty(),
        "background delivery must not ask willPresent"
    );
    t0.data(APP, "response id=hydrate action=drink\n");
    t0.line("T0 EXIT 2 0");
    t0.line("T0 END");
    t0.save("positive.t0");
}

#[test]
fn foreground_presents_only_what_delegate_allows() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let mut c = Center::new(APP);
    c.add(req("quiet", "", Trigger::Immediate), 10).unwrap();
    assert_eq!(c.tick(10, &mut d, &mut AppOut(&mut bus)), 1);
    assert_eq!(d.asked, ["quiet"]);
    assert!(bus.is_empty() && c.delivered().is_empty());

    d.present = present::LIST;
    c.add(req("list", "", Trigger::Immediate), 10).unwrap();
    c.tick(10, &mut d, &mut AppOut(&mut bus));
    assert!(bus.is_empty());
    assert_eq!(c.delivered().len(), 1);

    d.present = present::BANNER;
    c.add(req("loud", "", Trigger::Immediate), 10).unwrap();
    c.tick(10, &mut d, &mut AppOut(&mut bus));
    shell.sync(&mut bus);
    let b = shell.find("T-loud").unwrap();
    assert!(!b.sound, "sound not in presentation options");
    assert!(b.actions.is_empty(), "no category, no actions");
}

#[test]
fn pending_replace_remove_and_order() {
    let mut c = Center::new(APP);
    c.add(req("a", "", after(3000)), 0).unwrap();
    c.add(req("b", "", after(1000)), 0).unwrap();
    c.add(req("c", "", after(2000)), 0).unwrap();
    let ids = |c: &Center| -> Vec<String> { c.pending().iter().map(|r| r.id.clone()).collect() };
    assert_eq!(ids(&c), ["b", "c", "a"]);
    // Same identifier replaces, with the new trigger.
    c.add(req("a", "", after(500)), 0).unwrap();
    assert_eq!(ids(&c), ["a", "b", "c"]);
    c.remove_pending(&["b", "missing"]);
    assert_eq!(ids(&c), ["a", "c"]);
    c.remove_all_pending();
    assert!(c.pending().is_empty());
    let (mut bus, mut d) = (Bus::default(), Recorder::default());
    assert_eq!(c.tick(u64::MAX, &mut d, &mut AppOut(&mut bus)), 0);
}

#[test]
fn time_interval_trigger_rules() {
    assert_eq!(Trigger::interval(0, false), Err(Error::InvalidTrigger));
    assert_eq!(Trigger::interval(59_999, true), Err(Error::InvalidTrigger));
    assert!(Trigger::interval(60_000, true).is_ok());
    let mut c = Center::new(APP);
    let bad = Trigger::TimeInterval {
        interval_ms: 1000,
        repeats: true,
    };
    assert_eq!(c.add(req("r", "", bad), 0), Err(Error::InvalidTrigger));
    assert_eq!(
        c.add(req("o", "", after(2)), u64::MAX - 1),
        Err(Error::Overflow)
    );
    assert!(c.pending().is_empty());
}

#[test]
fn repeating_trigger_refires_and_replaces_banner() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let mut c = Center::new(APP);
    c.set_foreground(false);
    c.add(req("r", "", Trigger::interval(60_000, true).unwrap()), 0)
        .unwrap();
    assert_eq!(c.tick(180_000, &mut d, &mut AppOut(&mut bus)), 3);
    assert_eq!(c.pending().len(), 1, "repeating request stays pending");
    assert_eq!(c.delivered().len(), 1, "same id replaces delivered");
    assert_eq!(c.delivered()[0].date_ms, 180_000);
    shell.sync(&mut bus);
    assert_eq!(shell.banners.len(), 1);
    assert_eq!(shell.withdrawn.len(), 2);
    assert_eq!(c.tick(239_999, &mut d, &mut AppOut(&mut bus)), 0);
    assert_eq!(c.tick(240_000, &mut d, &mut AppOut(&mut bus)), 1);
}

#[test]
fn remove_delivered_withdraws_banners() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let mut c = Center::new(APP);
    c.set_foreground(false);
    for id in ["a", "b", "c"] {
        c.add(req(id, "", Trigger::Immediate), 0).unwrap();
    }
    c.tick(0, &mut d, &mut AppOut(&mut bus));
    shell.sync(&mut bus);
    assert_eq!(shell.banners.len(), 3);
    c.remove_delivered(&["b"], &mut AppOut(&mut bus));
    shell.sync(&mut bus);
    let left: Vec<&str> = c
        .delivered()
        .iter()
        .map(|n| n.request.id.as_str())
        .collect();
    assert_eq!(left, ["a", "c"]);
    assert!(shell.find("T-b").is_none() && shell.find("T-a").is_some());
    c.remove_all_delivered(&mut AppOut(&mut bus));
    shell.sync(&mut bus);
    assert!(shell.banners.is_empty() && c.delivered().is_empty());
}

#[test]
fn default_and_dismiss_actions() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let (mut c, key) = delivered_one(&mut bus, &mut shell, &mut d);
    shell.click(&mut bus, APP, key, None);
    let h = reply(&mut c, &mut bus, &mut d).unwrap();
    assert_eq!(
        h,
        Handled::Responded {
            action: DEFAULT_ACTION.into(),
            foreground: true
        }
    );

    // Plain dismissal: no callback, removed from the delivered list.
    let (mut c, key) = delivered_one(&mut bus, &mut shell, &mut d);
    let before = d.got.len();
    shell.close(&mut bus, APP, key);
    assert_eq!(reply(&mut c, &mut bus, &mut d), Ok(Handled::Dismissed));
    assert_eq!(d.got.len(), before);
    assert!(c.delivered().is_empty());

    // With CUSTOM_DISMISS the delegate hears the dismiss action.
    let (mut c, key) = delivered_one(&mut bus, &mut shell, &mut d);
    let mut w = water();
    w.options = category_opt::CUSTOM_DISMISS;
    c.set_categories(vec![w]).unwrap();
    shell.close(&mut bus, APP, key);
    reply(&mut c, &mut bus, &mut d).unwrap();
    assert_eq!(d.got.last().unwrap().action, DISMISS_ACTION);

    // A background action stays in the background.
    let (mut c, key) = delivered_one(&mut bus, &mut shell, &mut d);
    shell.click(&mut bus, APP, key, Some("snooze"));
    let h = reply(&mut c, &mut bus, &mut d).unwrap();
    assert_eq!(
        h,
        Handled::Responded {
            action: "snooze".into(),
            foreground: false
        }
    );
}

#[test]
fn bad_replies_do_not_reach_delegate() {
    let (mut bus, mut shell, mut d) = (Bus::default(), Shell::default(), Recorder::default());
    let (mut c, key) = delivered_one(&mut bus, &mut shell, &mut d);
    shell.click(&mut bus, APP, key, Some("not-an-action"));
    assert_eq!(reply(&mut c, &mut bus, &mut d), Err(Error::UnknownAction));
    shell.click(&mut bus, APP + 1, key, Some("drink"));
    assert_eq!(reply(&mut c, &mut bus, &mut d), Err(Error::WrongLaunch));
    shell.click(&mut bus, APP, key + 100, Some("drink"));
    assert_eq!(reply(&mut c, &mut bus, &mut d), Err(Error::Stale));
    let show = Msg::Withdraw { launch: APP, key }.encode();
    assert_eq!(c.handle(&show, &mut d), Err(Error::Malformed));
    assert!(d.got.is_empty());
    assert_eq!(c.delivered().len(), 1, "failed replies leave it delivered");

    // After removal the old banner key is stale.
    c.remove_delivered(&["a"], &mut AppOut(&mut bus));
    shell.click(&mut bus, APP, key, Some("drink"));
    assert_eq!(reply(&mut c, &mut bus, &mut d), Err(Error::Stale));
    assert!(d.got.is_empty());
}

#[test]
fn malformed_wire_is_rejected() {
    let good = Msg::Activate {
        launch: 2,
        key: 7,
        action: "drink".into(),
    }
    .encode();
    assert!(Msg::decode(&good).is_ok());
    for n in 0..good.len() {
        assert_eq!(
            Msg::decode(&good[..n]),
            Err(Error::Malformed),
            "truncated {n}"
        );
    }
    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(Msg::decode(&trailing), Err(Error::Malformed));
    let mut version = good.clone();
    version[0] = 1;
    assert_eq!(Msg::decode(&version), Err(Error::Malformed));
    let mut kind = good.clone();
    kind[1] = 9;
    assert_eq!(Msg::decode(&kind), Err(Error::Malformed));
    let mut utf8 = good.clone();
    let last = utf8.len() - 1;
    utf8[last] = 0xff;
    assert_eq!(Msg::decode(&utf8), Err(Error::Malformed));
    // Show with too many actions.
    let mut show = vec![0, 1];
    show.extend_from_slice(&[0; 12]);
    show.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
    show.push(MAX_ACTIONS as u8 + 1);
    assert_eq!(Msg::decode(&show), Err(Error::Malformed));
}

#[test]
fn limits() {
    let mut c = Center::new(APP);
    for i in 0..MAX_PENDING {
        c.add(req(&format!("p{i}"), "", after(1000)), 0).unwrap();
    }
    assert_eq!(
        c.add(req("one-more", "", after(1000)), 0),
        Err(Error::TooMany)
    );
    assert!(
        c.add(req("p0", "", after(9)), 0).is_ok(),
        "replace at the limit"
    );
    assert_eq!(c.add(req("", "", after(1)), 0), Err(Error::EmptyId));
    let long = "x".repeat(MAX_ID + 1);
    assert_eq!(c.add(req(&long, "", after(1)), 0), Err(Error::TooLong));
    let mut big = water();
    big.actions = (0..=MAX_ACTIONS)
        .map(|i| action(&format!("a{i}"), "A", 0))
        .collect();
    assert_eq!(c.set_categories(vec![big]), Err(Error::TooMany));
    assert_eq!(c.categories(), &[] as &[Category]);
    let mut w2 = water();
    w2.actions.truncate(1);
    c.set_categories(vec![water(), w2.clone()]).unwrap();
    assert_eq!(c.categories(), &[w2], "later category with same id wins");
}

#[test]
fn wire_vectors_match() {
    let text = include_str!("../vectors/wire.txt");
    let msgs = [
        (
            "show",
            Msg::Show(wire::Banner {
                launch: 2,
                key: 1,
                title: "Hydrate".into(),
                subtitle: String::new(),
                body: "Time for water".into(),
                sound: true,
                actions: vec![
                    wire::BannerAction {
                        id: "drink".into(),
                        title: "Drink".into(),
                        options: action_opt::FOREGROUND,
                    },
                    wire::BannerAction {
                        id: "snooze".into(),
                        title: "Later".into(),
                        options: 0,
                    },
                ],
            }),
        ),
        ("withdraw", Msg::Withdraw { launch: 2, key: 1 }),
        (
            "activate",
            Msg::Activate {
                launch: 2,
                key: 1,
                action: "drink".into(),
            },
        ),
        ("dismiss", Msg::Dismiss { launch: 2, key: 1 }),
    ];
    let mut seen = 0;
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let (name, hex) = line.split_once(' ').unwrap();
        let (_, m) = msgs.iter().find(|(n, _)| *n == name).unwrap();
        let got: String = m.encode().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, hex, "{name}");
        assert_eq!(&Msg::decode(&m.encode()).unwrap(), m);
        seen += 1;
    }
    assert_eq!(seen, msgs.len());
}

#[test]
fn unsupported_symbol_traps() {
    let mut t0 = Serial::default();
    t0.line("T0 START 2");
    for s in IMPLEMENTED {
        assert!(resolve(APP, s, &mut t0) < IMPLEMENTED.len());
    }
    assert_eq!(t0.lines.len(), 1, "implemented selectors emit nothing");
    let sym = "setBadgeCount:withCompletionHandler:";
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        resolve(APP, sym, &mut t0);
    }));
    assert!(r.is_err(), "unsupported must not return");
    let what = "un_setbadgecount_withcompletionh";
    assert_eq!(
        t0.lines.last().unwrap(),
        &format!("T0 UNSUPPORTED 2 {what}")
    );
    assert!(what.len() <= 32);
    assert!(what
        .bytes()
        .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'));
    assert_eq!(
        unsupported_name("UNCalendarNotificationTrigger"),
        "un_uncalendarnotificationtrigger"
    );
    t0.line("T0 EXIT 2 0");
    t0.line("T0 END");
    t0.save("unsupported.t0");
}
