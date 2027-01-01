//! launchd through F04's trap layer: plists loaded at boot and login, on-demand launch,
//! check-in/look-up rules, sessions, XPC bundles, KeepAlive, unsupported routines.
mod common;
use common::*;
use tirol_launchd::job::Domain;
use tirol_launchd::launchd::{Event, JOB_ROUTINES, XPC_PIPE_MSGH_ID};
use tirol_mig::bootstrap::{check_in, look_up};
use tirol_mig::codec::{parse_reply, request, Reply};
use tirol_mig::port::Mach;
use tirol_mig::wire::*;

const ECHOD: &[u8] = include_bytes!("../fixtures/LaunchDaemons/org.tirol.echod.plist");
const HIDDEN: &[u8] = include_bytes!("../fixtures/LaunchDaemons/org.tirol.hidden.plist");
const FLAKY: &[u8] = include_bytes!("../fixtures/LaunchDaemons/org.tirol.flaky.plist");
const INTERVAL: &[u8] = include_bytes!("../fixtures/LaunchDaemons/org.tirol.interval.plist");
const GUI_ECHO: &[u8] = include_bytes!("../fixtures/LaunchAgents/org.tirol.gui-echo.plist");
const BG_ECHO: &[u8] = include_bytes!("../fixtures/LaunchAgents/org.tirol.bg-echo.plist");
const HELPER_INFO: &[u8] = include_bytes!(
    "../fixtures/Demo.app/Contents/XPCServices/org.tirol.Demo.Helper.xpc/Contents/Info.plist"
);

const NOT_PRIVILEGED: i32 = 1100;
const UNKNOWN: i32 = 1102;
const ACTIVE: i32 = 1103;
const SEND_INVALID_DEST: u32 = 0x1000_0003;

fn arg(m: &mut Port, i: usize) -> String {
    m.g.p(m.p).args[i].clone()
}

/// The daemon: check in to the service named by its last argument, answer one echo,
/// exit 0.
fn echod(m: &mut Port, bp: u32) -> i32 {
    let name = m.g.p(m.p).args.last().unwrap().clone();
    let reply = m.reply_port();
    let rcv = match check_in(m, bp, reply, name.as_bytes()) {
        Ok(p) => p,
        Err(e) => return e,
    };
    echo_serve(m, rcv) as i32
}

/// Check in twice: the second answer is the exit status.
fn double(m: &mut Port, bp: u32) -> i32 {
    let name = arg(m, 1);
    let reply = m.reply_port();
    check_in(m, bp, reply, name.as_bytes()).unwrap();
    check_in(m, bp, reply, name.as_bytes()).err().unwrap_or(0)
}

/// HideUntilCheckIn: look up (hidden), check in, look up again (visible).
fn probe(m: &mut Port, bp: u32) -> i32 {
    let name = arg(m, 1);
    let reply = m.reply_port();
    let before = look_up(m, bp, reply, name.as_bytes()).err().unwrap_or(0);
    check_in(m, bp, reply, name.as_bytes()).unwrap();
    let after = look_up(m, bp, reply, name.as_bytes()).err().unwrap_or(0);
    if before == UNKNOWN && after == 0 {
        0
    } else {
        1
    }
}

fn fail(_: &mut Port, _: u32) -> i32 {
    1 << 8
}

fn world() -> World {
    let mut w = World::new();
    w.programs.insert("/usr/local/libexec/echod".into(), echod);
    w.programs
        .insert("/usr/local/libexec/double".into(), double);
    w.programs.insert("/usr/local/libexec/probe".into(), probe);
    w.programs.insert("/usr/local/libexec/fail".into(), fail);
    w.programs.insert("/Applications/Demo.app/Contents/XPCServices/org.tirol.Demo.Helper.xpc/Contents/MacOS/Helper".into(), echod_named_by_bundle);
    w.fs.put("/Library/LaunchDaemons/org.tirol.echod.plist", ECHOD);
    w
}

fn echod_named_by_bundle(m: &mut Port, bp: u32) -> i32 {
    m.g.p(m.p).args = vec!["Helper".into(), "org.tirol.Demo.Helper".into()];
    echod(m, bp)
}

fn spawns(w: &World) -> Vec<(String, &'static str)> {
    w.ld.events
        .iter()
        .filter_map(|e| match e {
            Event::Spawned { label, reason, .. } => Some((label.clone(), *reason)),
            _ => None,
        })
        .collect()
}

fn lookup(w: &mut World, p: usize, name: &str) -> Result<u32, i32> {
    w.as_proc(p, |m, bp| {
        let reply = m.reply_port();
        let r = look_up(m, bp, reply, name.as_bytes());
        m.mod_refs(reply, RIGHT_RECEIVE, -1);
        r
    })
}

fn echo(w: &mut World, p: usize, svc: u32, s: &str) -> Result<Vec<u8>, u32> {
    w.as_proc(p, |m, _| echo_call(m, svc, s.as_bytes()))
}

// ---------------------------------------------------------------- the gate cases

#[test]
fn on_demand_pair_declared_in_plist() {
    let mut w = world();
    let sys = w.boot();
    assert!(
        spawns(&w).is_empty(),
        "no RunAtLoad: nothing starts at boot"
    );
    let c = w.outsider(sys);
    let svc =
        lookup(&mut w, c, "org.tirol.echo").expect("declared service is found before it runs");
    assert!(spawns(&w).is_empty(), "a look-up alone does not launch");
    let got = echo(&mut w, c, svc, "hello").unwrap();
    assert_eq!(&got[..5], b"hello");
    assert_eq!(spawns(&w), vec![("org.tirol.echod".into(), "demand")]);
    assert!(w.ld.events.iter().any(
        |e| matches!(e, Event::CheckIn { code: 0, service, .. } if service == "org.tirol.echo")
    ));
    assert!(w
        .ld
        .events
        .iter()
        .any(|e| matches!(e, Event::Exited { status: 0, .. })));
    // launchd holds the service again (a new port) once the daemon is gone.
    let p = w.launchctl(0, &["print", "system/org.tirol.echod"]).stdout;
    assert!(
        p.contains("\"org.tirol.echo\" = { active = 0 }") && p.contains("runs = 1"),
        "{p}"
    );
    // Deviation (README): with no port-destroyed notification in F04 the old port died
    // with the daemon; a fresh look-up gets the renewed port and launches again.
    assert_eq!(echo(&mut w, c, svc, "again"), Err(SEND_INVALID_DEST));
    let svc2 = lookup(&mut w, c, "org.tirol.echo").unwrap();
    assert_eq!(&echo(&mut w, c, svc2, "again").unwrap()[..5], b"again");
    assert_eq!(spawns(&w).len(), 2);
    assert!(w.g.unsupported.is_empty(), "{:?}", w.g.unsupported);
    w.teardown();
}

#[test]
fn undeclared_service_is_unknown() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    assert_eq!(lookup(&mut w, c, "org.tirol.nobody"), Err(UNKNOWN));
    assert!(spawns(&w).is_empty());
    assert!(w
        .ld
        .events
        .iter()
        .any(|e| matches!(e, Event::LookUp { code: UNKNOWN, .. })));
    w.teardown();
}

// ---------------------------------------------------------------- check-in rules

#[test]
fn check_in_by_another_process_is_not_privileged() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    let r = w.as_proc(c, |m, bp| {
        let reply = m.reply_port();
        check_in(m, bp, reply, b"org.tirol.echo")
    });
    assert_eq!(r, Err(NOT_PRIVILEGED));
    // Strict check-in of an undeclared name: unknown, and nothing is created.
    let r = w.as_proc(c, |m, bp| {
        let reply = m.reply_port();
        check_in(m, bp, reply, b"org.tirol.new")
    });
    assert_eq!(r, Err(UNKNOWN));
    assert_eq!(w.g.unsupported, vec!["ld_dynamic_check_in".to_string()]);
    w.teardown();
}

#[test]
fn second_check_in_is_service_active() {
    let mut w = world();
    w.fs.put(
        "/Library/LaunchDaemons/org.tirol.double.plist",
        &String::from_utf8(ECHOD.to_vec())
            .unwrap()
            .replace("org.tirol.echod", "org.tirol.double")
            .replace("/usr/local/libexec/echod", "/usr/local/libexec/double")
            .into_bytes(),
    );
    w.fs.0
        .remove("/Library/LaunchDaemons/org.tirol.echod.plist");
    w.boot();
    let out = w.launchctl(0, &["kickstart", "system/org.tirol.double"]);
    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        w.ld.events
            .iter()
            .any(|e| matches!(e, Event::Exited { status: ACTIVE, .. })),
        "{:?}",
        w.ld.events
    );
    w.teardown();
}

#[test]
fn hide_until_check_in() {
    let mut w = world();
    w.fs.put("/Library/LaunchDaemons/org.tirol.hidden.plist", HIDDEN);
    let sys = w.boot();
    let c = w.outsider(sys);
    assert_eq!(lookup(&mut w, c, "org.tirol.hidden"), Err(UNKNOWN));
    assert_eq!(
        w.launchctl(0, &["kickstart", "system/org.tirol.hidden"])
            .code,
        0
    );
    assert!(
        w.ld.events.iter().any(
            |e| matches!(e, Event::Exited { status: 0, label, .. } if label == "org.tirol.hidden")
        ),
        "{:?}",
        w.ld.events
    );
    w.teardown();
}

// ---------------------------------------------------------------- domains

#[test]
fn per_user_session_domains() {
    let mut w = world();
    w.fs.put("/Library/LaunchAgents/org.tirol.gui-echo.plist", GUI_ECHO);
    w.fs.put(
        "/Users/u/Library/LaunchAgents/org.tirol.bg-echo.plist",
        BG_ECHO,
    );
    let sys = w.boot();
    let gui = w.login(501, "/Users/u");
    let app = w.outsider(gui);
    let root = w.outsider(sys);
    // The session sees its gui and user agents and the system daemons.
    for name in ["org.tirol.gui-echo", "org.tirol.bg-echo", "org.tirol.echo"] {
        let s = lookup(&mut w, app, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&echo(&mut w, app, s, "hi").unwrap()[..2], b"hi");
    }
    // The system domain does not see into sessions.
    assert_eq!(lookup(&mut w, root, "org.tirol.gui-echo"), Err(UNKNOWN));
    assert_eq!(lookup(&mut w, root, "org.tirol.bg-echo"), Err(UNKNOWN));
    let domains: Vec<Domain> = w.ld.jobs.iter().flatten().map(|j| j.job.domain).collect();
    assert!(domains.contains(&Domain::Gui(501)) && domains.contains(&Domain::User(501)));
    assert!(
        w.ld.find_job(Domain::User(501), "org.tirol.gui-echo")
            .is_none(),
        "an Aqua agent is not in user/"
    );
    assert!(
        w.ld.find_job(Domain::Gui(501), "org.tirol.bg-echo")
            .is_none(),
        "a Background agent is not in gui/"
    );
    // Another user's session is separate.
    let other = w.login(502, "/Users/v");
    let c2 = w.outsider(other);
    assert!(
        lookup(&mut w, c2, "org.tirol.gui-echo").is_ok(),
        "system-wide LaunchAgents load for every user"
    );
    assert_eq!(
        lookup(&mut w, c2, "org.tirol.bg-echo"),
        Err(UNKNOWN),
        "a home agent is its user's only"
    );
    // Logout: bootout gui/501 drops the session's jobs.
    assert_eq!(w.launchctl(501, &["bootout", "gui/501"]).code, 0);
    assert_eq!(lookup(&mut w, c2, "org.tirol.gui-echo").map(|_| ()), Ok(()));
    w.teardown();
}

#[test]
fn xpc_bundle_is_visible_to_its_app_only() {
    let mut w = world();
    w.fs.put(
        "/Applications/Demo.app/Contents/XPCServices/org.tirol.Demo.Helper.xpc/Contents/Info.plist",
        HELPER_INFO,
    );
    w.boot();
    let gui = w.login(501, "/Users/u");
    let app = w.outsider(gui);
    let other = w.outsider(gui);
    let owner = pid_of(app);
    let n = w.ld.attach_xpc_services(
        &mut Port::new(&mut w.g, LAUNCHD),
        &mut w.fs,
        owner,
        Domain::Gui(501),
        "/Applications/Demo.app",
    );
    assert_eq!(n, 1);
    // The app's bootstrap is its pid domain (it sees the session through it).
    let pd = w.ld.domain_port(Domain::Pid(owner)).unwrap();
    let b =
        w.g.ipc
            .insert_send(w.g.id(LAUNCHD), pd, w.g.id(app))
            .unwrap();
    w.g.p(app).bootstrap = b;
    let s = lookup(&mut w, app, "org.tirol.Demo.Helper").unwrap();
    assert_eq!(&echo(&mut w, app, s, "xpc").unwrap()[..3], b"xpc");
    assert!(
        lookup(&mut w, app, "org.tirol.echo").is_ok(),
        "the app still sees system services"
    );
    assert_eq!(lookup(&mut w, other, "org.tirol.Demo.Helper"), Err(UNKNOWN));
    // The app exits: its XPC services go with it.
    w.exit(app, 0);
    assert!(w
        .ld
        .find_job(Domain::Pid(owner), "org.tirol.Demo.Helper")
        .is_none());
    w.teardown();
}

// ---------------------------------------------------------------- lifecycle

#[test]
fn keepalive_restarts_then_throttles() {
    let mut w = world();
    w.fs.put("/Library/LaunchDaemons/org.tirol.flaky.plist", FLAKY);
    w.boot();
    let runs = spawns(&w)
        .iter()
        .filter(|(l, _)| l == "org.tirol.flaky")
        .count();
    assert_eq!(runs as u32, tirol_launchd::launchd::MAX_FAILS);
    assert!(w
        .ld
        .events
        .iter()
        .any(|e| matches!(e, Event::Throttled { label } if label == "org.tirol.flaky")));
    w.teardown();
}

#[test]
fn disabled_service_is_not_found_or_launched() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    assert_eq!(
        w.launchctl(0, &["disable", "system/org.tirol.echod"]).code,
        0
    );
    assert_eq!(lookup(&mut w, c, "org.tirol.echo"), Err(UNKNOWN));
    assert_eq!(
        w.launchctl(0, &["kickstart", "system/org.tirol.echod"])
            .code,
        119
    );
    assert_eq!(
        w.launchctl(0, &["enable", "system/org.tirol.echod"]).code,
        0
    );
    let s = lookup(&mut w, c, "org.tirol.echo").unwrap();
    assert!(echo(&mut w, c, s, "on").is_ok());
    w.teardown();
}

#[test]
fn spawn_failure_throttles_demand() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    let s = lookup(&mut w, c, "org.tirol.echo").unwrap();
    w.g.spawn_errno = Some(2);
    // A one-way message (no reply wait) makes demand.
    w.as_proc(c, |m, _| {
        let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
        let n = request(&mut b, s, PORT_NULL, 1, &NDR);
        b[0] = COPY_SEND;
        assert_eq!(m.msg(&mut b, SEND_MSG, n as u32, 0, 0, 0), 0);
    });
    for _ in 0..5 {
        w.settle();
    }
    let fails =
        w.ld.events
            .iter()
            .filter(|e| matches!(e, Event::SpawnFailed { errno: 2, .. }))
            .count();
    assert_eq!(fails as u32, tirol_launchd::launchd::MAX_FAILS);
    assert!(w
        .ld
        .events
        .iter()
        .any(|e| matches!(e, Event::Throttled { .. })));
    w.teardown();
}

#[test]
fn unload_drops_ports_and_stops_the_job() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    let s = lookup(&mut w, c, "org.tirol.echo").unwrap();
    assert_eq!(
        w.launchctl(0, &["bootout", "system/org.tirol.echod"]).code,
        0
    );
    assert_eq!(lookup(&mut w, c, "org.tirol.echo"), Err(UNKNOWN));
    assert_eq!(echo(&mut w, c, s, "gone"), Err(SEND_INVALID_DEST));
    w.teardown();
}

// ---------------------------------------------------------------- unsupported

fn raw(w: &mut World, p: usize, id: i32) -> Result<Reply, i32> {
    w.as_proc(p, |m, bp| {
        let reply = m.reply_port();
        let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
        let n = request(&mut b, bp, reply, id, &NDR);
        let kr = m.msg(
            &mut b,
            SEND_MSG | RCV_MSG,
            n as u32,
            (MAX_MSG + TRAILER_SIZE) as u32,
            reply,
            0,
        );
        m.mod_refs(reply, RIGHT_RECEIVE, -1);
        assert_eq!(kr, 0);
        parse_reply(&b, id, PORT_SEND, 0).0
    })
}

#[test]
fn other_routines_trap_unsupported() {
    let mut w = world();
    let sys = w.boot();
    let c = w.outsider(sys);
    assert_eq!(raw(&mut w, c, 401), Ok(Reply::Error(MIG_BAD_ID)));
    assert_eq!(
        raw(&mut w, c, XPC_PIPE_MSGH_ID),
        Ok(Reply::Error(MIG_BAD_ID))
    );
    assert_eq!(raw(&mut w, c, 999), Ok(Reply::Error(MIG_BAD_ID)));
    // Malformed look-up (right id, wrong size).
    assert_eq!(
        raw(&mut w, c, LOOK_UP2),
        Ok(Reply::Error(MIG_BAD_ARGUMENTS))
    );
    assert_eq!(
        w.g.unsupported,
        vec!["ld_reboot2", "ld_xpc_pipe", "ld_msgid_999"]
    );
    assert_eq!(JOB_ROUTINES[2], Some("check_in2"));
    assert_eq!(JOB_ROUTINES[4], Some("look_up2"));
    w.teardown();
}

#[test]
fn refused_plist_keys_are_unsupported() {
    let mut w = world();
    w.fs.put("/Library/LaunchDaemons/org.tirol.interval.plist", INTERVAL);
    w.fs.put(
        "/Library/LaunchDaemons/broken.plist",
        b"<plist><dict><key>Label</key>",
    );
    w.fs.put("/Library/LaunchDaemons/README", b"not a plist");
    w.boot();
    assert_eq!(w.g.unsupported, vec!["ld_startinterval"]);
    let failed: Vec<&str> =
        w.ld.events
            .iter()
            .filter_map(|e| match e {
                Event::LoadFailed { path, .. } => Some(path.as_str()),
                _ => None,
            })
            .collect();
    assert_eq!(
        failed,
        vec![
            "/Library/LaunchDaemons/broken.plist",
            "/Library/LaunchDaemons/org.tirol.interval.plist"
        ]
    );
    assert!(
        w.ld.find_job(Domain::System, "org.tirol.echod").is_some(),
        "one bad plist does not stop the rest"
    );
    w.teardown();
}

#[test]
fn duplicate_service_name_is_refused() {
    let mut w = world();
    let dup = String::from_utf8(ECHOD.to_vec()).unwrap().replace(
        "<string>org.tirol.echod</string>",
        "<string>org.tirol.zz-dup</string>",
    );
    w.fs.put(
        "/Library/LaunchDaemons/org.tirol.zz-dup.plist",
        dup.as_bytes(),
    );
    w.boot();
    assert!(w.ld.find_job(Domain::System, "org.tirol.zz-dup").is_none());
    assert!(
        w.ld.events
            .iter()
            .any(|e| matches!(e, Event::LoadFailed { why, .. } if why == "exists")),
        "{:?}",
        w.ld.events
    );
    w.teardown();
}

/// An app launchd started (a job) with a bundled XPC service: the app's own look-ups
/// see its pid domain although its bootstrap port is its job's.
fn demo_app(m: &mut Port, bp: u32) -> i32 {
    let reply = m.reply_port();
    let r = look_up(m, bp, reply, b"org.tirol.Demo.Helper");
    m.mod_refs(reply, RIGHT_RECEIVE, -1);
    match r {
        Ok(s) => match echo_call(m, s, b"from-app") {
            Ok(b) if b.starts_with(b"from-app") => 0,
            _ => 2,
        },
        Err(e) => e,
    }
}

#[test]
fn launched_app_sees_its_xpc_services() {
    let mut w = world();
    w.programs.insert(
        "/Applications/Demo.app/Contents/MacOS/Demo".into(),
        demo_app,
    );
    w.fs.put(
        "/Applications/Demo.app/Contents/XPCServices/org.tirol.Demo.Helper.xpc/Contents/Info.plist",
        HELPER_INFO,
    );
    w.fs.put("/Library/LaunchAgents/org.tirol.Demo.plist", b"<plist><dict><key>Label</key><string>org.tirol.Demo</string><key>Program</key><string>/Applications/Demo.app/Contents/MacOS/Demo</string></dict></plist>");
    w.boot();
    w.login(501, "/Users/u");
    let j = w.ld.find_job(Domain::Gui(501), "org.tirol.Demo").unwrap();
    // launchd spawns the app, attaches its bundle's services, then the app runs.
    let pid =
        w.ld.start(&mut Port::new(&mut w.g, LAUNCHD), j, "kickstart")
            .unwrap();
    w.ld.attach_xpc_services(
        &mut Port::new(&mut w.g, LAUNCHD),
        &mut w.fs,
        pid,
        Domain::Gui(501),
        "/Applications/Demo.app",
    );
    w.settle();
    assert!(
        w.ld.events.iter().any(
            |e| matches!(e, Event::Exited { label, status: 0, .. } if label == "org.tirol.Demo")
        ),
        "{:?}",
        w.ld.events
    );
    assert!(
        w.ld.find_job(Domain::Pid(pid), "org.tirol.Demo.Helper")
            .is_none(),
        "services went with the app"
    );
    w.teardown();
}
