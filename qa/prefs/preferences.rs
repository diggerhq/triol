#[path = "../../system/prefs/tests/common/mod.rs"]
mod common;

use common::{MemFs, World};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use tirol_prefs::{domain::ANY_APPLICATION, fs::UnixFs, proto::Status, store::Prefs};
use tirol_prefs::{Domain, Host, User, Value};

const APP: &str = "org.tirol.qa";

// Independent ranks. In particular the current user's global value outranks
// even an application-specific value belonging to any user.
fn domains() -> [Domain; 8] {
    use Host::{Any as Hx, Current as H};
    use User::{Any as Ux, Current as U};
    let g = ANY_APPLICATION;
    [
        (APP, U, H),
        (APP, U, Hx),
        (g, U, H),
        (g, U, Hx),
        (APP, Ux, H),
        (APP, Ux, Hx),
        (g, Ux, H),
        (g, Ux, Hx),
    ]
    .map(|(a, u, h)| Domain::new(a, u, h).unwrap())
}

#[test]
fn current_user_global_beats_any_user_app() {
    let mut w = World::with(1, MemFs::default(), true);
    let d = domains();
    w.client(0, |c, p| {
        for i in [3, 4] {
            c.set_value(p, "color", Some(&Value::Int(i as i64)), &d[i])
                .unwrap();
        }
        assert_eq!(
            c.copy_app_value(p, "color", APP),
            Ok(Some(Value::Int(3))),
            "current global must beat any-user app"
        );
    });
    w.teardown();
}

#[test]
fn every_persistent_subset() {
    let mut w = World::with(2, MemFs::default(), true);
    let d = domains();
    let mut previous = 0;
    // Gray code changes one binding per step, exercising removals and cache refresh.
    for n in 0..256u32 {
        let mask = n ^ (n >> 1);
        if mask != 0 {
            let rank = (mask ^ previous).trailing_zeros();
            let v = (mask & (1 << rank) != 0).then_some(Value::Int(rank.into()));
            let domain = &d[rank as usize];
            w.client(0, |c, p| {
                c.set_value(p, "color", v.as_ref(), domain).unwrap();
                c.synchronize(p, domain).unwrap();
            });
            w.client(1, |c, p| c.synchronize(p, domain).unwrap());
        }
        let expected = (mask != 0).then_some(Value::Int(mask.trailing_zeros().into()));
        w.client(1, |c, p| {
            assert_eq!(
                c.copy_app_value(p, "color", APP),
                Ok(expected),
                "mask {mask:08b}"
            );
        });
        previous = mask;
    }
    w.teardown();
}

#[test]
fn all_paths() {
    let files = [
        "~/Library/Preferences/ByHost/org.tirol.qa.UUID.plist",
        "~/Library/Preferences/org.tirol.qa.plist",
        "~/Library/Preferences/ByHost/.GlobalPreferences.UUID.plist",
        "~/Library/Preferences/.GlobalPreferences.plist",
        "/Library/Preferences/ByHost/org.tirol.qa.UUID.plist",
        "/Library/Preferences/org.tirol.qa.plist",
        "/Library/Preferences/ByHost/.GlobalPreferences.UUID.plist",
        "/Library/Preferences/.GlobalPreferences.plist",
    ];
    for (domain, file) in domains().iter().zip(files) {
        assert_eq!(
            domain.path("/home/qa/", common::HOST),
            file.replace('~', "/home/qa").replace("UUID", common::HOST)
        );
    }
}

#[test]
fn atomic_retry_and_binary_format() {
    let home = std::env::var("QA_HOME").unwrap();
    let path = PathBuf::from(&home).join("Library/Preferences/org.tirol.qa.plist");
    let d = &domains()[1];
    let mut store = Prefs::new(UnixFs, &home, common::HOST, false);
    store
        .set(d, "color", Some(Value::String("blue".into())))
        .unwrap();
    store.sync(d).unwrap();
    let old = fs::read(&path).unwrap();
    let mut handle = fs::File::open(&path).unwrap();
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, b"occupied").unwrap();
    store
        .set(d, "color", Some(Value::String("紫".into())))
        .unwrap();
    store.set(d, "flag", Some(Value::Bool(true))).unwrap();
    assert_eq!(store.sync(d), Err(Status::Io));
    assert_eq!(fs::read(&path).unwrap(), old);
    assert_eq!(fs::read(&tmp).unwrap(), b"occupied");
    fs::remove_file(&tmp).unwrap();
    store.sync(d).unwrap();
    let mut still_old = Vec::new();
    handle.read_to_end(&mut still_old).unwrap();
    assert_eq!(still_old, old, "replacement changed an open file");
    assert_ne!(fs::read(&path).unwrap(), old);
    assert!(!tmp.exists());
    // The runner independently decodes the new file with plistlib.
}

// Test-only Foundation adapter. These two dictionaries have process lifetime.
// The middle lookup goes through Y02 IPC. Replace this adapter when N04 lands.
#[test]
fn volatile_domains_with_foundation_stub() {
    use std::collections::BTreeMap;
    let argument = BTreeMap::from([("all", Value::Int(10)), ("volatile", Value::Int(11))]);
    let registration = BTreeMap::from([
        ("all", Value::Int(30)),
        ("volatile", Value::Int(31)),
        ("persistent", Value::Int(32)),
        ("fallback", Value::Int(33)),
    ]);
    let mut w = World::new(1);
    w.client(0, |c, p| {
        for key in ["all", "persistent"] {
            c.set_value(p, key, Some(&Value::Int(20)), &domains()[1])
                .unwrap();
        }
        for (key, expected) in [
            ("all", Some(10)),
            ("volatile", Some(11)),
            ("persistent", Some(20)),
            ("fallback", Some(33)),
            ("absent", None),
        ] {
            let actual = argument
                .get(key)
                .cloned()
                .or_else(|| c.copy_app_value(p, key, APP).unwrap())
                .or_else(|| registration.get(key).cloned());
            assert_eq!(actual, expected.map(Value::Int), "{key}");
        }
    });
    w.teardown();
}

// Demonstrate why treating NS names as CF application IDs cannot supply
// Foundation's search semantics. Only run explicitly against the unmodified pin.
#[test]
#[ignore = "N04 NSUserDefaults is missing"]
fn named_cf_domains_cannot_supply_ns_precedence() {
    let mut w = World::new(1);
    w.client(0, |c, p| {
        for (app, key, value) in [
            ("NSArgumentDomain", "color", 10),
            (APP, "color", 20),
            ("NSRegistrationDomain", "fallback", 30),
        ] {
            let d = Domain::new(app, User::Current, Host::Any).unwrap();
            c.set_value(p, key, Some(&Value::Int(value)), &d).unwrap();
        }
        let actual = ["color", "fallback"].map(|key| c.copy_app_value(p, key, APP).unwrap());
        assert_eq!(actual, [Some(Value::Int(10)), Some(Value::Int(30))]);
    });
    w.teardown();
}

#[test]
fn two_writers_merge_pending_keys_in_both_orders() {
    let mut w = World::new(2);
    let d = &domains()[1];
    for order in [[0, 1], [1, 0]] {
        for i in order {
            w.client(i, |c, p| {
                let value = Value::Int(i as i64);
                c.set_value(p, "winner", Some(&value), d).unwrap();
                c.set_value(p, &format!("writer{i}"), Some(&value), d)
                    .unwrap();
                c.set_value(p, "removed", (i == order[0]).then_some(&value), d)
                    .unwrap();
            });
        }
        for i in order.into_iter().rev() {
            w.client(i, |c, p| c.synchronize(p, d).unwrap());
        }
        let file = w.fs.get(&d.path(common::HOME, common::HOST)).unwrap();
        let expected = Value::Dict(
            [
                ("writer0".into(), Value::Int(0)),
                ("writer1".into(), Value::Int(1)),
                ("winner".into(), Value::Int(order[1] as i64)),
            ]
            .into(),
        );
        assert_eq!(tirol_prefs::plist::decode(&file).unwrap(), expected);
    }
    w.teardown();
}
