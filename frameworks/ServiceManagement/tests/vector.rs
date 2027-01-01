//! Replays vectors/v0.txt against the crate over the test stubs.
#![allow(clippy::drop_non_drop)] // explicit drops mark where a client's borrows end

mod stubs;

use stubs::*;
use tirol_servicemanagement::{Domain, Service, ServiceManagement, SmError, Status};

fn service(s: &str) -> Service {
    match s {
        "main" => Service::MainApp,
        "login" => Service::LoginItem(HELPER_ID.into()),
        "agent" => Service::Agent(AGENT_PLIST.into()),
        "daemon" => Service::Daemon(DAEMON_PLIST.into()),
        _ => panic!("unknown service {s}"),
    }
}

fn result(r: Result<(), SmError>) -> String {
    match r {
        Ok(()) => "ok".into(),
        Err(e) => snake(&format!("{e:?}")),
    }
}

fn snake(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[test]
fn replay_v0() {
    let text = include_str!("../vectors/v0.txt");
    let bundles = example_app();
    let mut fs = MemFs::default();
    let mut trap = TrapLog::default();
    let mut ld = FakeLaunchd::session(UID);
    let mut launch = 1;
    let mut steps = 0;
    let mut lines = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    assert_eq!(lines.next(), Some("v=0"));
    for (n, line) in lines.enumerate() {
        let (cmd, want) = match line.split_once(" -> ") {
            Some((c, w)) => (c, Some(w)),
            None => (line, None),
        };
        let t: Vec<&str> = cmd.split(' ').collect();
        let mut sm = ServiceManagement::new(UID, launch, &bundles, &mut ld, &mut fs, &mut trap);
        let got: Option<String> = match t[0] {
            "status" => Some(match sm.status(&service(t[1])) {
                Ok(Status::NotRegistered) => "not_registered".into(),
                Ok(Status::Enabled) => "enabled".into(),
                Ok(Status::RequiresApproval) => "requires_approval".into(),
                Ok(Status::NotFound) => "not_found".into(),
                Err(e) => result(Err(e)),
            }),
            "register" => Some(result(sm.register(&service(t[1])))),
            "unregister" => Some(result(sm.unregister(&service(t[1])))),
            "login" | "boot" => {
                let r = if t[0] == "login" {
                    sm.login()
                } else {
                    sm.boot()
                }
                .unwrap();
                Some(format!("loaded={} failed={}", r.loaded, r.failed))
            }
            "legacy" => Some(sm.login_item_set_enabled(t[1], t[2] == "on").to_string()),
            "call" => Some(result(sm.call(t[1]))),
            "restart" => {
                drop(sm);
                ld = FakeLaunchd::session(UID);
                launch += 1;
                None
            }
            "running" => {
                drop(sm);
                assert_eq!(t[1], "gui");
                assert!(ld.running(Domain::Gui(UID), t[2]), "step {n}: {line}");
                None
            }
            "jobs" => {
                drop(sm);
                Some(ld.jobs.len().to_string())
            }
            "trap" => {
                drop(sm);
                Some(trap.lines.last().cloned().unwrap_or_default())
            }
            "check" => {
                drop(sm);
                Some(
                    if success_run_passes(&trap).is_ok() {
                        "pass"
                    } else {
                        "fail"
                    }
                    .into(),
                )
            }
            op => panic!("step {n}: unknown op {op}"),
        };
        assert_eq!(got.as_deref(), want, "step {n}: {line}");
        steps += 1;
    }
    assert_eq!(steps, 36);
}
