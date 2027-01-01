//! The launchctl subset against a booted launchd.
mod common;
use common::*;
use tirol_launchd::launchd::Event;

const ECHOD: &[u8] = include_bytes!("../fixtures/LaunchDaemons/org.tirol.echod.plist");
const GUI_ECHO: &[u8] = include_bytes!("../fixtures/LaunchAgents/org.tirol.gui-echo.plist");

fn idle(_: &mut Port, _: u32) -> i32 {
    0
}

fn world() -> World {
    let mut w = World::new();
    w.programs.insert("/usr/local/libexec/echod".into(), idle);
    w.fs.put("/tmp/org.tirol.echod.plist", ECHOD);
    w.fs.put("/tmp/gui.plist", GUI_ECHO);
    w.boot();
    w
}

#[test]
fn bootstrap_print_bootout() {
    let mut w = world();
    let o = w.launchctl(0, &["bootstrap", "system", "/tmp/org.tirol.echod.plist"]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    let o = w.launchctl(0, &["bootstrap", "system", "/tmp/org.tirol.echod.plist"]);
    assert_eq!(o.code, 17, "{o:?}");
    let o = w.launchctl(0, &["print", "system/org.tirol.echod"]);
    assert_eq!(o.code, 0);
    assert!(
        o.stdout.starts_with("system/org.tirol.echod = {\n"),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains("\tstate = not running\n"));
    assert!(o.stdout.contains("\"org.tirol.echo\" = { active = 0 }"));
    let o = w.launchctl(0, &["print", "system"]);
    assert!(o.stdout.contains("org.tirol.echod") && o.stdout.contains("\"org.tirol.echo\""));
    assert_eq!(w.launchctl(0, &["print", "system/none"]).code, 113);
    assert_eq!(
        w.launchctl(0, &["bootout", "system/org.tirol.echod"]).code,
        0
    );
    assert_eq!(
        w.launchctl(0, &["bootout", "system/org.tirol.echod"]).code,
        113
    );
    w.teardown();
}

#[test]
fn kickstart_and_list() {
    let mut w = world();
    w.launchctl(0, &["bootstrap", "system", "/tmp/org.tirol.echod.plist"]);
    let o = w.launchctl(0, &["kickstart", "-p", "system/org.tirol.echod"]);
    assert_eq!(o.code, 0);
    assert!(o.stdout.starts_with("service spawned with pid: "), "{o:?}");
    let o = w.launchctl(0, &["list"]);
    assert!(o.stdout.starts_with("PID\tStatus\tLabel\n"));
    assert!(o.stdout.contains("-\t0\torg.tirol.echod\n"), "{}", o.stdout);
    let o = w.launchctl(0, &["list", "org.tirol.echod"]);
    assert!(o.stdout.contains("\"LastExitStatus\" = 0;"), "{}", o.stdout);
    assert_eq!(
        w.launchctl(0, &["blame", "system/org.tirol.echod"]).stdout,
        "(not running)\n"
    );
    assert_eq!(w.launchctl(0, &["kickstart", "system/none"]).code, 113);
    w.teardown();
}

#[test]
fn users_are_confined_to_their_session() {
    let mut w = world();
    w.login(501, "/Users/u");
    assert_eq!(
        w.launchctl(501, &["bootstrap", "system", "/tmp/org.tirol.echod.plist"])
            .code,
        1
    );
    assert_eq!(
        w.launchctl(501, &["bootstrap", "gui/502", "/tmp/gui.plist"])
            .code,
        1
    );
    assert_eq!(
        w.launchctl(501, &["bootstrap", "gui/501", "/tmp/gui.plist"])
            .code,
        0
    );
    assert_eq!(w.launchctl(501, &["disable", "system/org.tirol.x"]).code, 1);
    assert_eq!(
        w.launchctl(501, &["bootstrap", "gui/777", "/tmp/gui.plist"])
            .code,
        1
    );
    assert_eq!(
        w.launchctl(0, &["bootstrap", "gui/777", "/tmp/gui.plist"])
            .code,
        113
    );
    w.teardown();
}

#[test]
fn legacy_load_unload() {
    let mut w = world();
    let o = w.launchctl(0, &["load", "-w", "/tmp/org.tirol.echod.plist"]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    assert!(w
        .ld
        .find_job(tirol_launchd::job::Domain::System, "org.tirol.echod")
        .is_some());
    let o = w.launchctl(0, &["unload", "-w", "/tmp/org.tirol.echod.plist"]);
    assert_eq!(o.code, 0);
    let o = w.launchctl(0, &["load", "/tmp/org.tirol.echod.plist"]);
    assert!(o.stderr.contains("service is disabled"), "{o:?}");
    let o = w.launchctl(0, &["load", "/tmp/missing.plist"]);
    assert!(o.stderr.contains("No such file"));
    w.teardown();
}

#[test]
fn unknown_verbs_are_unsupported() {
    let mut w = world();
    assert_eq!(w.launchctl(0, &["version"]).code, 0);
    assert_eq!(w.launchctl(0, &["managerpid"]).stdout, "1\n");
    let o = w.launchctl(0, &["procinfo", "1"]);
    assert_eq!(o.code, 64);
    let o = w.launchctl(0, &["Set-Env!", "A"]);
    assert_eq!(o.code, 64);
    assert_eq!(w.launchctl(0, &[]).code, 64);
    assert_eq!(
        w.g.unsupported,
        vec!["launchctl_procinfo", "launchctl_setenv"]
    );
    assert!(w
        .ld
        .events
        .iter()
        .any(|e| matches!(e, Event::Unsupported(s) if s == "launchctl_procinfo")));
    w.teardown();
}
