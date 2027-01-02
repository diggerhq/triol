//! The `launchctl` subset, run against launchd's state. In the guest the tool reaches
//! launchd through its bootstrap port; the command semantics live here so they are the
//! same in host tests.
//!
//! Implemented: `bootstrap`, `bootout`, `enable`, `disable`, `kickstart [-k] [-p]`,
//! `print` (domain or service), `list [label]`, `load [-w]`, `unload [-w]`, `blame`,
//! `managerpid`, `version`. Anything else prints `Unrecognized subcommand` style text,
//! exits 64 and is reported as `T0 UNSUPPORTED launchctl_<verb>`.
//!
//! Output text and exit codes are this implementation's; where the README says
//! "unverified" they are not yet compared with a Mac capture.
use crate::job::{parse_service_target, Domain};
use crate::launchd::{Event, Fs, Host, Launchd, LoadError};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn ok(stdout: String) -> Out {
    Out {
        code: 0,
        stdout,
        stderr: String::new(),
    }
}
fn err(code: i32, stderr: String) -> Out {
    Out {
        code,
        stdout: String::new(),
        stderr,
    }
}

pub const EX_USAGE: i32 = 64;
/// `launchctl print`/`kickstart` of a missing service (unverified).
pub const E_NO_SERVICE: i32 = 113;
pub const EIO: i32 = 5;
pub const EEXIST: i32 = 17;
pub const EINVAL: i32 = 22;
pub const EPERM: i32 = 1;

fn verb_name(v: &str) -> String {
    let mut s: String = v
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(22)
        .collect();
    if s.is_empty() {
        s.push('x');
    }
    format!("launchctl_{s}")
}

/// Run `launchctl argv[1..]` as user `uid` (the caller's session domain is `gui/<uid>`,
/// or `system` for uid 0).
pub fn run<H: Host, F: Fs>(
    ld: &mut Launchd,
    h: &mut H,
    fs: &mut F,
    uid: u32,
    argv: &[&str],
) -> Out {
    let Some((&verb, args)) = argv.split_first() else {
        return err(
            EX_USAGE,
            "Usage: launchctl <subcommand> ... | help [subcommand]\n".into(),
        );
    };
    let own = if uid == 0 {
        Domain::System
    } else {
        Domain::Gui(uid)
    };
    let may = |d: Domain| -> bool {
        uid == 0
            || match d {
                Domain::Gui(u) | Domain::User(u) => u == uid,
                _ => false,
            }
    };
    match verb {
        "version" => ok("Tirol launchd (launchd-842.92.1 base)\n".into()),
        "managerpid" => ok("1\n".into()),
        "bootstrap" | "bootout" if args.is_empty() => err(
            EX_USAGE,
            format!("Usage: launchctl {verb} <domain-target> [service-path ...]\n"),
        ),
        "bootstrap" => {
            let Some(d) = Domain::parse(args[0]) else {
                return err(
                    EINVAL,
                    format!("Bad request.\nCould not parse domain target: {}\n", args[0]),
                );
            };
            if !may(d) {
                return err(
                    EPERM,
                    "Bootstrap failed: 1: Operation not permitted\n".into(),
                );
            }
            if !ld.has_domain(d) {
                return err(
                    E_NO_SERVICE,
                    format!(
                        "Bootstrap failed: 113: Could not find domain {}\n",
                        d.name()
                    ),
                );
            }
            let mut code = 0;
            let mut e = String::new();
            for p in &args[1..] {
                if let Err(c) = bootstrap_path(ld, h, fs, d, p) {
                    code = c;
                    e.push_str(&format!("Bootstrap failed: {c}: {}\n", strerror(c)));
                }
            }
            if args.len() == 1 {
                return err(
                    EX_USAGE,
                    "Usage: launchctl bootstrap <domain-target> <service-path> ...\n".into(),
                );
            }
            Out {
                code,
                stdout: String::new(),
                stderr: e,
            }
        }
        "bootout" => {
            let (d, label) =
                if let Some((d, l)) = parse_service_target(args[0]).filter(|_| args.len() == 1) {
                    (d, Some(String::from(l)))
                } else if let Some(d) = Domain::parse(args[0]) {
                    let l = args.get(1).and_then(|p| label_of(fs, p));
                    if args.len() > 1 && l.is_none() {
                        return err(EIO, "Boot-out failed: 5: Input/output error\n".into());
                    }
                    (d, l)
                } else {
                    return err(
                        EINVAL,
                        format!("Bad request.\nCould not parse target: {}\n", args[0]),
                    );
                };
            if !may(d) {
                return err(
                    EPERM,
                    "Boot-out failed: 1: Operation not permitted\n".into(),
                );
            }
            match label {
                Some(l) => match ld.find_job(d, &l) {
                    Some(i) => {
                        ld.unload(h, i);
                        ok(String::new())
                    }
                    None => err(
                        E_NO_SERVICE,
                        "Boot-out failed: 113: Could not find specified service\n".into(),
                    ),
                },
                None => {
                    if !ld.has_domain(d) || d == Domain::System {
                        return err(
                            EPERM,
                            "Boot-out failed: 1: Operation not permitted\n".into(),
                        );
                    }
                    ld.close_domain(h, d);
                    ok(String::new())
                }
            }
        }
        "enable" | "disable" => {
            let Some((d, l)) = args.first().and_then(|a| parse_service_target(a)) else {
                return err(
                    EX_USAGE,
                    format!("Usage: launchctl {verb} <service-target>\n"),
                );
            };
            if !may(d) {
                return err(
                    EPERM,
                    format!("Could not {verb} service: 1: Operation not permitted\n"),
                );
            }
            ld.set_disabled(d, l, verb == "disable");
            ok(String::new())
        }
        "kickstart" => {
            let (mut kill, mut print) = (false, false);
            let mut target = None;
            for a in args {
                match *a {
                    "-k" => kill = true,
                    "-p" => print = true,
                    "-s" => {
                        ld_unsupported(ld, h, "launchctl_kickstart_s");
                        return err(EX_USAGE, "Unsupported option: -s\n".into());
                    }
                    t => target = Some(t),
                }
            }
            let Some((d, l)) = target.and_then(parse_service_target) else {
                return err(
                    EX_USAGE,
                    "Usage: launchctl kickstart [-kp] <service-target>\n".into(),
                );
            };
            if !may(d) {
                return err(
                    EPERM,
                    "Could not kickstart service: 1: Operation not permitted\n".into(),
                );
            }
            let Some(i) = ld.find_job(d, l) else {
                return err(
                    E_NO_SERVICE,
                    format!(
                        "Could not find service \"{l}\" in domain for {}\n",
                        d.name()
                    ),
                );
            };
            if ld.disabled(d, l) {
                return err(
                    119,
                    "Could not kickstart service: 119: Service is disabled\n".into(),
                );
            }
            if let Some(pid) = ld.jobs[i].as_ref().and_then(|r| r.pid) {
                if !kill {
                    return if print {
                        ok(format!("service spawned with pid: {pid}\n"))
                    } else {
                        ok(String::new())
                    };
                }
                // -k: the old instance is killed; the restart follows its exit.
                h.kill(pid, 9);
                ld.jobs[i].as_mut().unwrap().last_reason = "kickstart";
                return ok(String::new());
            }
            match ld.start(h, i, "kickstart") {
                Some(pid) if print => ok(format!("service spawned with pid: {pid}\n")),
                Some(_) => ok(String::new()),
                None => err(
                    EIO,
                    "Could not kickstart service: 5: Input/output error\n".into(),
                ),
            }
        }
        "print" => {
            let Some(t) = args.first() else {
                return err(
                    EX_USAGE,
                    "Usage: launchctl print <domain-target | service-target>\n".into(),
                );
            };
            if let Some(d) = Domain::parse(t) {
                if !ld.has_domain(d) {
                    return err(
                        E_NO_SERVICE,
                        format!("Could not find domain for {}\n", d.name()),
                    );
                }
                return ok(print_domain(ld, d));
            }
            let Some((d, l)) = parse_service_target(t) else {
                return err(
                    EINVAL,
                    format!("Bad request.\nCould not parse target: {t}\n"),
                );
            };
            match ld.find_job(d, l) {
                Some(i) => ok(print_service(ld, i)),
                None => err(
                    E_NO_SERVICE,
                    format!(
                        "Could not find service \"{l}\" in domain for {}\n",
                        d.name()
                    ),
                ),
            }
        }
        "blame" => {
            let Some((d, l)) = args.first().and_then(|a| parse_service_target(a)) else {
                return err(EX_USAGE, "Usage: launchctl blame <service-target>\n".into());
            };
            match ld.find_job(d, l).and_then(|i| ld.jobs[i].as_ref()) {
                Some(r) if r.pid.is_some() => ok(format!("{}\n", r.last_reason)),
                Some(_) => ok("(not running)\n".into()),
                None => err(
                    E_NO_SERVICE,
                    format!(
                        "Could not find service \"{l}\" in domain for {}\n",
                        d.name()
                    ),
                ),
            }
        }
        "list" => {
            let chain = ld.chain(own);
            if let Some(l) = args.first() {
                let i = chain.iter().find_map(|d| ld.find_job(*d, l));
                return match i.and_then(|i| ld.jobs[i].as_ref()) {
                    Some(r) => {
                        let mut s = String::from("{\n");
                        s.push_str(&format!("\t\"Label\" = \"{}\";\n", r.job.label));
                        if let Some(st) = r.last_exit {
                            s.push_str(&format!("\t\"LastExitStatus\" = {st};\n"));
                        }
                        if let Some(p) = r.pid {
                            s.push_str(&format!("\t\"PID\" = {p};\n"));
                        }
                        s.push_str(&format!("\t\"Program\" = \"{}\";\n", r.job.program));
                        s.push_str("};\n");
                        ok(s)
                    }
                    None => err(
                        E_NO_SERVICE,
                        format!("Could not find service \"{l}\" in domain for port\n"),
                    ),
                };
            }
            let mut s = String::from("PID\tStatus\tLabel\n");
            for r in ld.jobs.iter().flatten().filter(|r| r.job.domain == own) {
                let pid = r.pid.map(|p| format!("{p}")).unwrap_or_else(|| "-".into());
                s.push_str(&format!(
                    "{pid}\t{}\t{}\n",
                    r.last_exit.unwrap_or(0),
                    r.job.label
                ));
            }
            ok(s)
        }
        "load" | "unload" => {
            let mut w = false;
            let mut paths = Vec::new();
            for a in args {
                match *a {
                    "-w" => w = true,
                    "-F" | "-S" | "-D" => {
                        ld_unsupported(ld, h, "launchctl_load_flags");
                        return err(EX_USAGE, format!("Unsupported option: {a}\n"));
                    }
                    p => paths.push(p),
                }
            }
            if paths.is_empty() {
                return err(
                    EX_USAGE,
                    format!("Usage: launchctl {verb} [-w] <path> ...\n"),
                );
            }
            let d = if uid == 0 {
                Domain::System
            } else {
                Domain::Gui(uid)
            };
            let mut stderr = String::new();
            for p in paths {
                let Some(l) = label_of(fs, p) else {
                    stderr.push_str(&format!("{p}: No such file or directory\n"));
                    continue;
                };
                if w {
                    ld.set_disabled(d, &l, verb == "unload");
                }
                if verb == "load" {
                    if ld.disabled(d, &l) {
                        stderr.push_str(&format!("{p}: service is disabled\n"));
                        continue;
                    }
                    if let Err(c) = bootstrap_path(ld, h, fs, d, p) {
                        stderr.push_str(&format!("Load failed: {c}: {}\n", strerror(c)));
                    }
                } else if let Some(i) = ld.find_job(d, &l) {
                    ld.unload(h, i);
                } else {
                    stderr.push_str("Unload failed: 113: Could not find specified service\n");
                }
            }
            // Legacy load/unload report errors on stderr and still exit 0.
            Out {
                code: 0,
                stdout: String::new(),
                stderr,
            }
        }
        _ => {
            let what = verb_name(verb);
            ld_unsupported(ld, h, &what);
            err(EX_USAGE, format!("Unrecognized subcommand: {verb}\n"))
        }
    }
}

fn ld_unsupported<H: Host>(ld: &mut Launchd, h: &mut H, what: &str) {
    h.unsupported(what);
    ld.events.push(Event::Unsupported(String::from(what)));
}

fn strerror(c: i32) -> &'static str {
    match c {
        EEXIST => "Service is already loaded",
        EINVAL => "Invalid argument",
        EPERM => "Operation not permitted",
        _ => "Input/output error",
    }
}

fn label_of<F: Fs>(fs: &mut F, path: &str) -> Option<String> {
    let v = crate::plist::parse(&fs.read(path)?).ok()?;
    v.get("Label")?.as_str().map(String::from)
}

fn bootstrap_path<H: Host, F: Fs>(
    ld: &mut Launchd,
    h: &mut H,
    fs: &mut F,
    d: Domain,
    path: &str,
) -> Result<(), i32> {
    let bytes = fs.read(path).ok_or(EIO)?;
    let v = crate::plist::parse(&bytes).map_err(|_| EIO)?;
    let job = match crate::job::from_plist(&v, path, d) {
        Ok(j) => j,
        Err(crate::job::JobError::Invalid(_)) => return Err(EIO),
        Err(crate::job::JobError::Unsupported(w)) => {
            ld_unsupported(ld, h, &w);
            return Err(EIO);
        }
    };
    match ld.load(h, job) {
        Ok(_) => Ok(()),
        Err(LoadError::Exists) => Err(EEXIST),
        Err(_) => Err(EIO),
    }
}

fn state(r: &crate::launchd::JobRec) -> &'static str {
    if r.pid.is_some() {
        "running"
    } else {
        "not running"
    }
}

pub fn print_service(ld: &Launchd, i: usize) -> String {
    let r = ld.jobs[i].as_ref().unwrap();
    let j = &r.job;
    let mut s = format!("{}/{} = {{\n", j.domain.name(), j.label);
    let path = match &j.origin {
        crate::job::Origin::Plist(p) => p.clone(),
        crate::job::Origin::XpcBundle { path, .. } => path.clone(),
    };
    s.push_str(&format!("\tpath = {path}\n"));
    s.push_str(&format!("\tstate = {}\n", state(r)));
    s.push_str(&format!("\tprogram = {}\n", j.program));
    s.push_str(&format!("\truns = {}\n", r.runs));
    if let Some(p) = r.pid {
        s.push_str(&format!("\tpid = {p}\n"));
    }
    if let Some(e) = r.last_exit {
        s.push_str(&format!("\tlast exit code = {e}\n"));
    }
    if ld.disabled(j.domain, &j.label) {
        s.push_str("\tdisabled = true\n");
    }
    if !j.services.is_empty() {
        s.push_str("\tendpoints = {\n");
        for m in &j.services {
            let active = ld
                .svcs
                .iter()
                .flatten()
                .any(|x| x.domain == j.domain && x.name == m.name && x.active);
            s.push_str(&format!(
                "\t\t\"{}\" = {{ active = {} }}\n",
                m.name,
                if active { 1 } else { 0 }
            ));
        }
        s.push_str("\t}\n");
    }
    s.push_str("}\n");
    s
}

pub fn print_domain(ld: &Launchd, d: Domain) -> String {
    let mut s = format!("{} = {{\n\tservices = {{\n", d.name());
    for r in ld.jobs.iter().flatten().filter(|r| r.job.domain == d) {
        let pid = r.pid.unwrap_or(0);
        s.push_str(&format!(
            "\t\t{pid:>8} {:>8} \t{}\n",
            r.last_exit
                .map(|e| format!("{e}"))
                .unwrap_or_else(|| "-".into()),
            r.job.label
        ));
    }
    s.push_str("\t}\n\tendpoints = {\n");
    for x in ld.svcs.iter().flatten().filter(|x| x.domain == d) {
        s.push_str(&format!("\t\t\"{}\"\n", x.name));
    }
    s.push_str("\t}\n}\n");
    s
}
