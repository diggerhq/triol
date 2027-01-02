//! U19 host scenarios over the stubs in tests/stubs.
#![allow(clippy::drop_non_drop)] // explicit drops mark where a client's borrows end

mod stubs;

use stubs::*;
use tirol_servicemanagement::store;
use tirol_servicemanagement::{
    Domain, LaunchdJobs, Replay, Service, ServiceManagement, SmError, Status, DB_PATH,
};

fn login() -> Service {
    Service::LoginItem(HELPER_ID.into())
}
fn agent() -> Service {
    Service::Agent(AGENT_PLIST.into())
}
fn daemon() -> Service {
    Service::Daemon(DAEMON_PLIST.into())
}

/// Evidence (positive): register a login item and an agent, restart the session, launchd
/// starts both and status reports enabled; unregister removes them, also after a restart.
#[test]
fn login_item_and_agent_survive_session_restart() {
    let bundles = example_app();
    let mut fs = MemFs::default();
    let mut trap = TrapLog::default();

    // Session 1: the app registers.
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.status(&login()), Ok(Status::NotRegistered));
        assert_eq!(sm.status(&agent()), Ok(Status::NotRegistered));
        sm.register(&login()).unwrap();
        sm.register(&agent()).unwrap();
        assert_eq!(sm.status(&login()), Ok(Status::Enabled));
        assert_eq!(sm.status(&agent()), Ok(Status::Enabled));
    }
    assert!(ld.loaded(Domain::Gui(UID), HELPER_ID));
    assert!(ld.loaded(Domain::Gui(UID), AGENT_LABEL));
    drop(ld);

    // Session restart: launchd, the app and all memory are gone; only the file system stays.
    let mut ld = FakeLaunchd::session(UID);
    assert!(ld.jobs.is_empty());
    {
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        let r = sm.login().unwrap();
        assert_eq!((r.loaded, r.failed), (2, 0));
    }
    assert!(ld.running(Domain::Gui(UID), HELPER_ID));
    assert!(ld.running(Domain::Gui(UID), AGENT_LABEL));
    let programs: Vec<&str> = ld.started.iter().map(|s| s.2.as_str()).collect();
    assert_eq!(
        programs,
        [
            format!("{APP}/Contents/Library/LoginItems/Helper.app/Contents/MacOS/Helper"),
            format!("{APP}/Contents/Resources/agent"),
        ]
    );
    {
        let mut sm = ServiceManagement::new(UID, 3, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.status(&login()), Ok(Status::Enabled));
        assert_eq!(sm.status(&agent()), Ok(Status::Enabled));
        sm.unregister(&login()).unwrap();
        sm.unregister(&agent()).unwrap();
        assert_eq!(sm.status(&login()), Ok(Status::NotRegistered));
        assert_eq!(sm.status(&agent()), Ok(Status::NotRegistered));
    }
    assert!(ld.jobs.is_empty());

    // A further restart starts nothing.
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 4, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.login().unwrap().loaded, 0);
    }
    assert!(ld.started.is_empty());
    assert_eq!(success_run_passes(&trap), Ok(()));
}

/// Evidence (negative control): a call outside the implemented set traps with its symbol
/// name and the success check catches it.
#[test]
fn unsupported_symbol_traps_and_fails_the_check() {
    let bundles = example_app();
    let (mut ld, mut fs, mut trap) = (
        FakeLaunchd::session(UID),
        MemFs::default(),
        TrapLog::default(),
    );
    {
        let mut sm = ServiceManagement::new(UID, 7, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.call("SMJobBless"), Err(SmError::Unsupported));
        assert_eq!(sm.call("SMAppService.registerAndReturnError:"), Ok(()));
    }
    assert_eq!(trap.lines, ["T0 UNSUPPORTED 7 sm_smjobbless"]);
    assert_eq!(
        success_run_passes(&trap),
        Err("T0 UNSUPPORTED 7 sm_smjobbless".into())
    );
}

#[test]
fn every_known_unsupported_symbol_traps_with_a_contract_name() {
    use tirol_servicemanagement::symbols::{trap_name, IMPLEMENTED, UNSUPPORTED_KNOWN};
    let bundles = example_app();
    let (mut ld, mut fs, mut trap) = (
        FakeLaunchd::session(UID),
        MemFs::default(),
        TrapLog::default(),
    );
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        for s in UNSUPPORTED_KNOWN {
            assert!(!IMPLEMENTED.contains(s));
            assert_eq!(sm.call(s), Err(SmError::Unsupported), "{s}");
        }
    }
    assert_eq!(trap.lines.len(), UNSUPPORTED_KNOWN.len());
    for (line, s) in trap.lines.iter().zip(UNSUPPORTED_KNOWN) {
        let what = line.strip_prefix("T0 UNSUPPORTED 1 ").unwrap();
        assert_eq!(what, trap_name(s));
        assert!(
            what.len() <= 32
                && what
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
    }
    assert_eq!(
        trap_name("SMAppService.statusForLegacyURL:"),
        "sm_smappservice_statusforlegacyu"
    );
}

#[test]
fn main_app_registers_itself_as_login_item() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        sm.register(&Service::MainApp).unwrap();
        assert_eq!(
            sm.register(&Service::MainApp),
            Err(SmError::AlreadyRegistered)
        );
    }
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        sm.login().unwrap();
        assert_eq!(sm.status(&Service::MainApp), Ok(Status::Enabled));
    }
    assert_eq!(ld.started[0].2, format!("{APP}/Contents/MacOS/Example"));
}

#[test]
fn daemon_requires_approval_then_loads_at_boot() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        sm.register(&daemon()).unwrap();
        assert_eq!(sm.status(&daemon()), Ok(Status::RequiresApproval));
        assert_eq!(sm.boot().unwrap().loaded, 0);
    }
    assert!(!ld.loaded(Domain::System, DAEMON_LABEL));
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        sm.approve(&daemon()).unwrap();
        assert_eq!(sm.status(&daemon()), Ok(Status::Enabled));
    }
    assert!(ld.running(Domain::System, DAEMON_LABEL));
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(
            sm.login().unwrap().loaded,
            0,
            "daemons are not session jobs"
        );
        assert_eq!(sm.boot().unwrap().loaded, 1);
        sm.unregister(&daemon()).unwrap();
    }
    assert!(!ld.loaded(Domain::System, DAEMON_LABEL));
}

#[test]
fn legacy_set_enabled_persists_and_disables() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        assert!(sm.login_item_set_enabled(HELPER_ID, true));
        assert!(sm.login_item_set_enabled(HELPER_ID, true), "idempotent");
        assert!(!sm.login_item_set_enabled("org.example.missing", true));
        // The same label through SMAppService clashes.
        assert_eq!(sm.register(&login()), Err(SmError::AlreadyRegistered));
    }
    let mut ld = FakeLaunchd::session(UID);
    {
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        sm.login().unwrap();
    }
    assert!(ld.running(Domain::Gui(UID), HELPER_ID));
    {
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        assert!(sm.login_item_set_enabled(HELPER_ID, false));
        assert!(sm.login_item_set_enabled(HELPER_ID, false), "idempotent");
    }
    assert!(ld.jobs.is_empty());
}

#[test]
fn missing_targets_report_not_found_and_refuse_registration() {
    let bundles = example_app();
    let (mut ld, mut fs, mut trap) = (
        FakeLaunchd::session(UID),
        MemFs::default(),
        TrapLog::default(),
    );
    let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
    for (svc, err) in [
        (
            Service::LoginItem("org.example.nope".into()),
            SmError::JobNotFound,
        ),
        (Service::LoginItem("../x".into()), SmError::JobNotFound),
        (
            Service::Agent("nope.plist".into()),
            SmError::JobPlistNotFound,
        ),
        (
            Service::Agent("../../LaunchDaemons/org.example.daemon.plist".into()),
            SmError::JobPlistNotFound,
        ),
        (
            Service::Agent("org.example.agent".into()),
            SmError::JobPlistNotFound,
        ),
        (
            Service::Daemon(AGENT_PLIST.into()),
            SmError::JobPlistNotFound,
        ),
    ] {
        assert_eq!(sm.status(&svc), Ok(Status::NotFound), "{svc:?}");
        assert_eq!(sm.register(&svc), Err(err), "{svc:?}");
    }
    assert_eq!(sm.unregister(&agent()), Err(SmError::JobNotFound));
}

#[test]
fn process_outside_a_bundle_is_unavailable() {
    let mut bundles = example_app();
    bundles.main = None;
    let (mut ld, mut fs, mut trap) = (
        FakeLaunchd::session(UID),
        MemFs::default(),
        TrapLog::default(),
    );
    let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
    assert_eq!(sm.register(&agent()), Err(SmError::ServiceUnavailable));
    assert_eq!(sm.status(&agent()), Ok(Status::NotFound));
}

#[test]
fn invalid_job_plists_are_rejected() {
    let cases: &[&[u8]] = &[
        b"not a plist",
        b"<plist><array/></plist>",
        b"<plist><dict><key>Label</key><string>x</string></dict></plist>",
        b"<plist><dict><key>Program</key><string>/bin/x</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>x</string><key>BundleProgram</key><string>/abs</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>x</string><key>BundleProgram</key><string>a/../../b</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>x</string><key>Program</key><string>rel</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>x</string><key>Program</key><string>/p</string><key>RunAtLoad</key><string>yes</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>x</string><key>Label</key><string>y</string></dict></plist>",
        b"<plist><dict><key>Label</key><string>a/b</string><key>Program</key><string>/p</string></dict></plist>",
    ];
    for (i, c) in cases.iter().enumerate() {
        let mut bundles = example_app();
        bundles.files.insert(
            format!("{APP}/Contents/Library/LaunchAgents/{AGENT_PLIST}"),
            c.to_vec(),
        );
        let (mut ld, mut fs, mut trap) = (
            FakeLaunchd::session(UID),
            MemFs::default(),
            TrapLog::default(),
        );
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(
            sm.register(&agent()),
            Err(SmError::InvalidPlist),
            "case {i}"
        );
        assert_eq!(sm.status(&agent()), Ok(Status::NotFound), "case {i}");
    }
}

#[test]
fn registration_without_a_session_loads_at_next_login() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::default(); // gui/501 not open
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        sm.register(&agent()).unwrap();
        assert_eq!(sm.status(&agent()), Ok(Status::Enabled));
    }
    assert!(ld.jobs.is_empty());
    let mut ld = FakeLaunchd::session(UID);
    ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap)
        .login()
        .unwrap();
    assert!(ld.running(Domain::Gui(UID), AGENT_LABEL));
}

#[test]
fn launchd_failure_rolls_back_and_read_only_store_fails() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    ld.fail_loads = true;
    {
        let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.register(&agent()), Err(SmError::InternalFailure));
        assert_eq!(sm.status(&agent()), Ok(Status::NotRegistered));
    }
    let mut ld = FakeLaunchd::session(UID);
    fs.read_only = true;
    let mut sm = ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap);
    assert_eq!(sm.register(&agent()), Err(SmError::InternalFailure));
    drop(sm);
    assert!(
        ld.jobs.is_empty(),
        "nothing loaded without a durable record"
    );
}

#[test]
fn other_users_registrations_stay_in_their_session() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap)
        .register(&agent())
        .unwrap();
    // Both users' sessions are open: a cross-user load would succeed if attempted.
    let mut ld = FakeLaunchd::session(502);
    ld.open_gui.push(UID);
    {
        let mut sm = ServiceManagement::new(502, 2, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.login().unwrap(), Replay::default());
        assert_eq!(sm.status(&agent()), Ok(Status::NotRegistered));
    }
    assert!(
        ld.attempts.is_empty(),
        "login of 502 touched {:?}",
        ld.attempts
    );
    assert!(ld.jobs.is_empty());
}

#[test]
fn corrupt_store_is_an_error_not_an_empty_list() {
    let bundles = example_app();
    let (mut fs, mut trap) = (MemFs::default(), TrapLog::default());
    let mut ld = FakeLaunchd::session(UID);
    ServiceManagement::new(UID, 1, &bundles, &mut ld, &mut fs, &mut trap)
        .register(&agent())
        .unwrap();
    let good = fs.files[DB_PATH].clone();
    let mut bad = good.clone();
    let n = bad.len();
    bad[n - 2] = b'g'; // non-hex in the last field
    for b in [
        bad,
        b"tirol-sm v=1\n".to_vec(),
        good[..good.len() - 1].to_vec(),
        Vec::new(),
    ] {
        fs.files.insert(DB_PATH.into(), b);
        let mut ld = FakeLaunchd::session(UID);
        let mut sm = ServiceManagement::new(UID, 2, &bundles, &mut ld, &mut fs, &mut trap);
        assert_eq!(sm.login(), Err(SmError::InternalFailure));
        assert_eq!(sm.status(&agent()), Err(SmError::InternalFailure));
        assert_eq!(sm.register(&login()), Err(SmError::InternalFailure));
    }
    assert!(store::decode(&good).is_ok());
}

#[test]
fn store_round_trips_awkward_strings() {
    use store::{Kind, Record};
    let r = Record {
        uid: 0,
        kind: Kind::Legacy,
        approved: true,
        run_at_load: false,
        owner: "a b\nc".into(),
        name: String::new(),
        label: "l".into(),
        program: "/p q".into(),
        arguments: vec!["".into(), "x y".into(), "ü".into()],
    };
    let bytes = store::encode(std::slice::from_ref(&r)).unwrap();
    assert_eq!(store::decode(&bytes).unwrap(), [r]);
    assert_eq!(store::decode(b"tirol-sm v=0\n").unwrap(), []);
}
