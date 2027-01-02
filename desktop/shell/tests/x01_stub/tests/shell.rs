//! Shell logic over the X01 stand-in host. Each test drives `Shell::step` with
//! replay events and reads the state line the grader also reads.

use tirol_shell::input::{Event, Key};
use tirol_shell::layout::*;
use tirol_shell::Shell;
use tirol_shell_x01_stub::{Records, StubHost};

fn click(i: usize) -> Event {
    let r = tile_rect(i);
    Event::Click {
        x: (r.x + r.w / 2) as u16,
        y: (r.y + r.h / 2) as u16,
    }
}

fn drive(events: &[Event]) -> (Shell, StubHost, Records) {
    let out = Records::default();
    let mut host = StubHost::new(out.clone());
    let mut shell = Shell::new();
    let mut sink = out.clone();
    for ev in events {
        shell.step(&mut host, *ev, &mut sink);
    }
    shell.sync(&mut host);
    (shell, host, out)
}

fn state(s: &Shell) -> String {
    s.state_line(0).as_str().to_string()
}

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(key).and_then(|w| w.strip_prefix('=')))
        .unwrap_or_else(|| panic!("{key} missing in {line}"))
}

const SUPER_Q: [Event; 3] = [
    Event::KeyDown(Key::Super),
    Event::KeyDown(Key::Q),
    Event::KeyUp(Key::Super),
];

#[test]
fn launch_three_apps() {
    let (s, host, _) = drive(&[click(0), click(1), click(2)]);
    let l = state(&s);
    assert_eq!(field(&l, "running"), "NOTES:2,SKETCH:3,TALLY:4", "{l}");
    assert_eq!(field(&l, "focus"), "TALLY:4", "{l}");
    assert_eq!(host.live(), (3, 3));
}

#[test]
fn relaunch_focuses_instead_of_duplicating() {
    let (s, host, _) = drive(&[click(0), click(1), click(0)]);
    let l = state(&s);
    assert_eq!(field(&l, "focus"), "NOTES:2", "{l}");
    assert_eq!(host.live(), (2, 2));
}

#[test]
fn quit_reaps_running_entry() {
    let mut ev = vec![click(0), click(1)];
    ev.extend_from_slice(&SUPER_Q);
    let (s, host, out) = drive(&ev);
    let l = state(&s);
    assert_eq!(host.live(), (1, 1));
    if cfg!(feature = "stale-running") {
        // The negative control keeps the quit app listed.
        assert_eq!(field(&l, "running"), "NOTES:2,SKETCH:3", "{l}");
    } else {
        assert_eq!(field(&l, "running"), "NOTES:2", "{l}");
        assert_eq!(field(&l, "focus"), "NOTES:2", "{l}");
    }
    let recs = out.take();
    assert!(recs.iter().any(|r| r == "T0 EXIT 3 0"), "{recs:?}");
}

#[test]
fn switcher_wraps_in_mru_order() {
    let mut ev = vec![click(0), click(1), click(2), Event::KeyDown(Key::Super)];
    // Super+Tab starts at the second most recent; four steps over three
    // apps wrap round to it again.
    ev.extend([Event::KeyDown(Key::Tab); 4]);
    ev.push(Event::KeyUp(Key::Super));
    let (s, _, _) = drive(&ev);
    let l = state(&s);
    assert_eq!(field(&l, "switcher"), "-", "{l}");
    assert_eq!(field(&l, "focus"), "SKETCH:3", "{l}");
}

#[test]
fn unimplemented_app_traps_unsupported() {
    let (s, host, out) = drive(&[click(4)]);
    let recs = out.take();
    assert!(
        recs.iter().any(|r| r == "T0 UNSUPPORTED 1 shell_settings"),
        "{recs:?}"
    );
    assert_eq!(field(&state(&s), "running"), "-");
    assert_eq!(host.live(), (0, 0));
}

#[test]
fn layout_matches_vector() {
    let json = include_str!("../../../vectors/layout.json");
    let has = |s: String| assert!(json.contains(&s), "layout.json lacks {s}");
    has(format!("\"width\": {WIDTH}, \"height\": {HEIGHT}"));
    has(format!("\"bar_h\": {BAR_H}"));
    has(format!(
        "\"x\": {CHIP_X}, \"y\": {CHIP_Y}, \"h\": {CHIP_H}, \"pad\": {CHIP_PAD}"
    ));
    has(format!(
        "\"gap\": {MENU_GAP}, \"w\": {MENU_W}, \"drop_w\": {DROP_W}, \"item_h\": {DROP_ITEM_H}"
    ));
    has(format!(
        "\"bell\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}}}",
        BELL.x, BELL.y, BELL.w, BELL.h
    ));
    has(format!(
        "\"rail\": {{\"w\": {RAIL_W}, \"tile\": {TILE}, \"tile_x\": {TILE_X}, \"tile_y0\": {TILE_Y0}, \"step\": {TILE_STEP}, \"run_x\": {RUN_X}, \"run_w\": {RUN_W}, \"run_h\": {RUN_H}}}"
    ));
    has(format!("\"title_h\": {TITLE_H}"));
    has(format!(
        "\"switcher\": {{\"tile\": {SW_TILE}, \"gap\": {SW_GAP}, \"y\": {SW_Y}, \"h\": {SW_H}}}"
    ));
    for (name, r) in [("files", FILES), ("toast", TOAST_RECT), ("center", CENTER)] {
        has(format!(
            "\"{name}\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}",
            r.x, r.y, r.w, r.h
        ));
    }
    let w0 = tirol_shell_x01_stub::window_rect(0);
    let w1 = tirol_shell_x01_stub::window_rect(1);
    has(format!(
        "\"x0\": {}, \"dx\": {}, \"y0\": {}, \"dy\": {}, \"w\": {}, \"h\": {}",
        w0.x,
        w1.x - w0.x,
        w0.y,
        w1.y - w0.y,
        w0.w,
        w0.h
    ));
    for (k, v) in [
        ("WALL", WALL),
        ("BAR", BAR),
        ("RAIL", RAIL),
        ("RUNNING", RUNNING),
        ("RING", RING),
        ("TITLE_IDLE", TITLE_IDLE),
        ("PANEL", PANEL),
        ("SWITCHER", SWITCHER),
        ("BADGE", BADGE),
        ("TOAST", TOAST),
    ] {
        has(format!("\"{k}\": \"{v:06x}\""));
    }
    for app in tirol_shell::apps::CATALOG {
        has(format!(
            "{{\"name\": \"{}\", \"accent\": \"{:06x}\"}}",
            app.name, app.accent
        ));
    }
}

#[test]
fn launcher_placement_and_hit_routing() {
    use tirol_shell::host::WindowHost;
    use tirol_shell::shell::Step;
    let (mut s, mut h, mut out) = drive(&[click(0), click(1)]);
    let pinned = s.launcher().work_area();
    assert_eq!((pinned.x, pinned.y, pinned.w, pinned.h), (64, 28, 736, 572));
    assert_eq!(
        s.step(&mut h, Event::AutoHide(true), &mut out),
        Step::Redraw
    );
    let full = s.launcher().work_area();
    assert_eq!((full.x, full.y, full.w, full.h), (0, 28, 800, 572));
    assert_eq!(h.windows()[0].rect.x, 32);
    s.step(&mut h, Event::Click { x: 40, y: 120 }, &mut out);
    assert_eq!(s.focused(), Some((0, 2)));
    for (x, y, expected) in [
        (0, 27, false),
        (1, 28, false),
        (0, 28, true),
        (63, 599, false),
    ] {
        assert_eq!(
            s.step(&mut h, Event::Motion { x, y }, &mut out) == Step::Redraw,
            expected
        );
    }
    assert_eq!(
        s.step(&mut h, Event::AutoHide(true), &mut out),
        Step::Continue
    );
    assert!(s.launcher().visible());
    assert_eq!(s.launcher().work_area(), full);
    s.step(&mut h, Event::Click { x: 40, y: 120 }, &mut out);
    assert_eq!(s.focused(), Some((1, 3)));
    assert_eq!(
        s.step(&mut h, Event::Motion { x: 64, y: 120 }, &mut out),
        Step::Redraw
    );
    assert!(!s.launcher().visible());
    s.step(&mut h, Event::AutoHide(false), &mut out);
    assert_eq!(s.launcher().work_area(), pinned);
    assert_eq!(h.windows()[0].rect.x, 96);
}

#[test]
fn redraw_without_checkpoint() {
    use tirol_shell_x01_stub::run;
    let mut frame = vec![0; WIDTH * HEIGHT];
    for (e, pixel) in [
        (Event::AutoHide(true), WALL),
        (Event::Motion { x: 0, y: 40 }, RAIL),
        (Event::AutoHide(false), RAIL),
    ] {
        run(
            &[Event::AutoHide(true), e, Event::End],
            &[0; 16],
            &mut frame,
            &Records::default(),
            |_| {},
            |_, _| panic!(),
        );
        assert_eq!(frame[40 * WIDTH], pixel);
    }
}
