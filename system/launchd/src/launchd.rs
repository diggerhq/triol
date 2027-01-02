//! PID 1: domains, jobs, Mach services and the bootstrap server.
//!
//! Each domain (system, `user/<uid>`, `gui/<uid>`, `pid/<pid>`) has a bootstrap port
//! for processes launchd did not start. Each loaded job has its own bootstrap port, set
//! as the job's bootstrap special port when it is spawned, so a request names its caller
//! by the port it arrives on. (XNU's launchd identifies the caller from the audit
//! trailer; F04 has no audit trailer yet.) Every declared Mach service has a port whose
//! receive right launchd holds until the job checks in; a client may look it up and send
//! to it before the job runs. A queued message on an idle service is *demand*, and
//! launchd then spawns the job (launchd-842 `machservice_watch`; here `Host::pending`,
//! which in the guest is a kevent `EVFILT_MACHPORT`, K04).
//!
//! Semantics follow launchd-842 `core.c` (`job_mig_check_in2`, `job_mig_look_up2`,
//! `machservice_*`), pinned in `third_party/launchd-842`, with the differences listed in
//! README.md. The code is original Rust, not a translation of core.c.
use crate::job::{self, Domain, Job, JobError};
use crate::plist;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tirol_mig::codec::*;
use tirol_mig::port::{release, Mach};
use tirol_mig::wire::*;

// bootstrap.h / bootstrap_priv.h
pub const BOOTSTRAP_NAME_IN_USE: i32 = 1101;
pub const BOOTSTRAP_PER_PID_SERVICE: u64 = 1 << 0;
pub const BOOTSTRAP_PRIVILEGED_SERVER: u64 = 1 << 3;
pub const BOOTSTRAP_SPECIFIC_INSTANCE: u64 = 1 << 5;
pub const BOOTSTRAP_STRICT_CHECKIN: u64 = 1 << 6;
pub const BOOTSTRAP_STRICT_LOOKUP: u64 = 1 << 7;
/// libxpc's pipe routine message id: how current macOS libSystem asks launchd for most
/// things, including `bootstrap_look_up`. Not implemented (see README).
pub const XPC_PIPE_MSGH_ID: i32 = 0x1000_0000;

/// Routines of launchd-842's `job` subsystem (job.defs), from id 400. `None` marks a
/// `skip` slot.
pub const JOB_ROUTINES: [Option<&str>; 40] = [
    Some("create_server"),
    Some("reboot2"),
    Some("check_in2"),
    Some("register2"),
    Some("look_up2"),
    Some("send_signal"),
    Some("parent"),
    Some("post_fork_ping"),
    Some("info"),
    Some("subset"),
    None,
    Some("take_subset"),
    Some("getsocket"),
    None,
    None,
    None,
    Some("swap_integer"),
    Some("log"),
    Some("lookup_per_user_context"),
    Some("move_subset"),
    Some("swap_complex"),
    Some("log_drain"),
    Some("log_forward"),
    Some("kickstart"),
    None,
    Some("lookup_children"),
    Some("switch_to_session"),
    None,
    Some("pid_is_managed"),
    Some("port_for_label"),
    Some("init_session"),
    Some("set_security_session"),
    None,
    None,
    None,
    Some("spawn2"),
    Some("get_root_bootstrap"),
    Some("legacy_ipc_request"),
    Some("get_listener_port_rights"),
    Some("register_gui_session"),
];

/// Consecutive exits without a check-in after which demand no longer respawns a job
/// (launchd throttles such a job; it has no clock here).
pub const MAX_FAILS: u32 = 3;

/// What launchd needs from the kernel besides Mach traps.
pub trait Host: Mach {
    /// Start `job` (F06 `posix_spawn` subset) with a send right to `bootstrap` (a receive
    /// right in launchd's space) as its bootstrap special port. Returns the pid or an errno.
    fn spawn(&mut self, job: &Job, bootstrap: u32) -> Result<u32, i32>;
    /// A message is queued on `port`, whose receive right launchd holds.
    fn pending(&mut self, port: u32) -> bool;
    /// Send `sig` to `pid`. The exit comes back through `Launchd::exited`.
    fn kill(&mut self, pid: u32, sig: u32) -> i32;
    /// An entry point this launchd does not implement was used: `T0 UNSUPPORTED`.
    fn unsupported(&mut self, what: &str);
}

/// Files, for plists and bundles (the guest VFS; a map in tests).
pub trait Fs {
    fn read(&mut self, path: &str) -> Option<Vec<u8>>;
    /// File names in a directory, any order; empty when missing.
    fn list(&mut self, dir: &str) -> Vec<String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Loaded {
        domain: Domain,
        label: String,
    },
    LoadFailed {
        path: String,
        why: String,
    },
    Spawned {
        label: String,
        pid: u32,
        reason: &'static str,
    },
    SpawnFailed {
        label: String,
        errno: i32,
    },
    Throttled {
        label: String,
    },
    Exited {
        label: String,
        pid: u32,
        status: i32,
    },
    CheckIn {
        label: String,
        service: String,
        code: i32,
    },
    LookUp {
        domain: Domain,
        service: String,
        code: i32,
    },
    Unsupported(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// Label or a Mach service name already present in the domain.
    Exists,
    NoDomain,
    /// Ports could not be created.
    NoMemory,
}

pub struct JobRec {
    pub job: Job,
    pub pid: Option<u32>,
    /// The job's bootstrap port (receive right in launchd's space).
    pub bport: u32,
    pub runs: u32,
    pub fails: u32,
    pub last_exit: Option<i32>,
    pub last_reason: &'static str,
    pub checked_in: bool,
}

pub struct Svc {
    pub name: String,
    pub domain: Domain,
    pub job: usize,
    /// Receive (until check-in) and send right under one name in launchd's space.
    pub port: u32,
    pub active: bool,
    pub ever_active: bool,
    pub hide: bool,
}

struct BPort {
    port: u32,
    domain: Domain,
    job: Option<usize>,
}

pub struct Launchd {
    pub jobs: Vec<Option<JobRec>>,
    pub svcs: Vec<Option<Svc>>,
    bports: Vec<BPort>,
    /// Domains and their parent (the owner's domain for `pid/<pid>`).
    domains: Vec<(Domain, Option<Domain>)>,
    /// `launchctl enable/disable` overrides: (domain, label, disabled).
    overrides: Vec<(Domain, String, bool)>,
    pub events: Vec<Event>,
}

/// A port with a receive and a send right under one name, made by sending it to itself
/// with MAKE_SEND (`mach_port_insert_right` is a task-port MIG routine F04 lacks).
fn make_port<M: Mach>(m: &mut M) -> Option<u32> {
    let port = m.reply_port();
    if port == PORT_NULL {
        return None;
    }
    let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
    let size = HEADER_SIZE + 4 + DESC_SIZE;
    let words = [
        u32::from(MAKE_SEND) | BITS_COMPLEX,
        size as u32,
        port,
        PORT_NULL,
        PORT_NULL,
        0,
        1,
        port,
        0,
        u32::from(MAKE_SEND) << 16,
    ];
    for (i, w) in words.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let kr = m.msg(
        &mut b,
        SEND_MSG | RCV_MSG | SEND_TIMEOUT | RCV_TIMEOUT,
        size as u32,
        (MAX_MSG + TRAILER_SIZE) as u32,
        port,
        0,
    );
    let got = Request::parse(&b);
    if kr == MSG_SUCCESS
        && got.ndesc == 1
        && got.desc[0]
            == (Carried {
                name: port,
                ty: PORT_SEND,
            })
    {
        return Some(port);
    }
    if kr == MSG_SUCCESS {
        release(m, got.desc_rights().as_slice());
    }
    m.mod_refs(port, RIGHT_RECEIVE, -1);
    None
}

fn c_string(b: &[u8]) -> Option<&[u8]> {
    b.iter().position(|&c| c == 0).map(|n| &b[..n])
}

impl Default for Launchd {
    fn default() -> Self {
        Self::new()
    }
}

impl Launchd {
    pub const fn new() -> Self {
        Launchd {
            jobs: Vec::new(),
            svcs: Vec::new(),
            bports: Vec::new(),
            domains: Vec::new(),
            overrides: Vec::new(),
            events: Vec::new(),
        }
    }

    fn note<H: Host>(&mut self, h: &mut H, e: Event) {
        if let Event::Unsupported(w) = &e {
            h.unsupported(w);
        }
        self.events.push(e);
    }

    pub fn has_domain(&self, d: Domain) -> bool {
        self.domains.iter().any(|(x, _)| *x == d)
    }

    /// Create a domain and its bootstrap port for processes launchd did not start.
    /// Returns that port (a receive right in launchd's space).
    pub fn open_domain<M: Mach>(
        &mut self,
        m: &mut M,
        d: Domain,
        parent: Option<Domain>,
    ) -> Option<u32> {
        if let Some(b) = self
            .bports
            .iter()
            .find(|b| b.domain == d && b.job.is_none())
        {
            return Some(b.port);
        }
        let port = m.reply_port();
        if port == PORT_NULL {
            return None;
        }
        self.domains.push((d, parent));
        self.bports.push(BPort {
            port,
            domain: d,
            job: None,
        });
        Some(port)
    }

    pub fn domain_port(&self, d: Domain) -> Option<u32> {
        self.bports
            .iter()
            .find(|b| b.domain == d && b.job.is_none())
            .map(|b| b.port)
    }

    /// Look-up order from a domain: itself, then the domains it inherits from.
    pub fn chain(&self, d: Domain) -> Vec<Domain> {
        let mut out = Vec::new();
        let mut cur = Some(d);
        while let Some(x) = cur {
            if out.contains(&x) {
                break;
            }
            out.push(x);
            cur = match x {
                Domain::Pid(_) => self
                    .domains
                    .iter()
                    .find(|(y, _)| *y == x)
                    .and_then(|(_, p)| *p),
                Domain::Gui(u) => Some(Domain::User(u)),
                Domain::User(_) => Some(Domain::System),
                Domain::System => None,
            };
        }
        out
    }

    pub fn find_job(&self, d: Domain, label: &str) -> Option<usize> {
        self.jobs.iter().position(|j| {
            j.as_ref()
                .is_some_and(|j| j.job.domain == d && j.job.label == label)
        })
    }

    fn find_svc(&self, d: Domain, name: &[u8]) -> Option<usize> {
        self.svcs.iter().position(|s| {
            s.as_ref()
                .is_some_and(|s| s.domain == d && s.name.as_bytes() == name)
        })
    }

    pub fn disabled(&self, d: Domain, label: &str) -> bool {
        let over = self
            .overrides
            .iter()
            .rev()
            .find(|(x, l, _)| *x == d && l == label);
        match over {
            Some((_, _, dis)) => *dis,
            None => self
                .find_job(d, label)
                .and_then(|i| self.jobs[i].as_ref())
                .is_some_and(|j| j.job.disabled),
        }
    }

    pub fn set_disabled(&mut self, d: Domain, label: &str, disabled: bool) {
        self.overrides.push((d, String::from(label), disabled));
    }

    /// Load `job` into its domain: make its bootstrap port and service ports, then start
    /// it if `RunAtLoad` and enabled.
    pub fn load<H: Host>(&mut self, h: &mut H, job: Job) -> Result<usize, LoadError> {
        let d = job.domain;
        if !self.has_domain(d) {
            return Err(LoadError::NoDomain);
        }
        if self.find_job(d, &job.label).is_some() {
            return Err(LoadError::Exists);
        }
        for (i, s) in job.services.iter().enumerate() {
            if self.find_svc(d, s.name.as_bytes()).is_some()
                || job.services[..i].iter().any(|t| t.name == s.name)
            {
                return Err(LoadError::Exists);
            }
        }
        let bport = h.reply_port();
        if bport == PORT_NULL {
            return Err(LoadError::NoMemory);
        }
        let mut ports = Vec::new();
        for _ in &job.services {
            match make_port(h) {
                Some(p) => ports.push(p),
                None => {
                    for p in ports {
                        h.mod_refs(p, RIGHT_RECEIVE, -1);
                        h.deallocate(p);
                    }
                    h.mod_refs(bport, RIGHT_RECEIVE, -1);
                    return Err(LoadError::NoMemory);
                }
            }
        }
        let idx = match self.jobs.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.jobs.push(None);
                self.jobs.len() - 1
            }
        };
        for (s, port) in job.services.iter().zip(ports) {
            let svc = Svc {
                name: s.name.clone(),
                domain: d,
                job: idx,
                port,
                active: false,
                ever_active: false,
                hide: s.hide_until_check_in,
            };
            match self.svcs.iter().position(Option::is_none) {
                Some(i) => self.svcs[i] = Some(svc),
                None => self.svcs.push(Some(svc)),
            }
        }
        self.bports.push(BPort {
            port: bport,
            domain: d,
            job: Some(idx),
        });
        let label = job.label.clone();
        let run = job.run_at_load;
        self.jobs[idx] = Some(JobRec {
            job,
            pid: None,
            bport,
            runs: 0,
            fails: 0,
            last_exit: None,
            last_reason: "",
            checked_in: false,
        });
        self.events.push(Event::Loaded {
            domain: d,
            label: label.clone(),
        });
        if run && !self.disabled(d, &label) {
            self.start(h, idx, "runatload");
        }
        Ok(idx)
    }

    /// Parse and load a plist file into `d` (LaunchDaemons and `launchctl bootstrap`).
    pub fn load_plist<H: Host>(
        &mut self,
        h: &mut H,
        bytes: &[u8],
        path: &str,
        d: Domain,
    ) -> Result<usize, String> {
        let v = plist::parse(bytes).map_err(String::from)?;
        let job = match job::from_plist(&v, path, d) {
            Ok(j) => j,
            Err(JobError::Invalid(w)) => return Err(String::from(w)),
            Err(JobError::Unsupported(w)) => {
                self.note(h, Event::Unsupported(w.clone()));
                return Err(w);
            }
        };
        self.load(h, job)
            .map_err(|e| format!("{e:?}").to_lowercase())
    }

    /// Start job `i` now, if it is not running.
    pub fn start<H: Host>(&mut self, h: &mut H, i: usize, reason: &'static str) -> Option<u32> {
        let r = self.jobs[i].as_mut()?;
        if r.pid.is_some() {
            return r.pid;
        }
        match h.spawn(&r.job, r.bport) {
            Ok(pid) => {
                r.pid = Some(pid);
                r.runs += 1;
                r.last_reason = reason;
                r.checked_in = false;
                let label = r.job.label.clone();
                self.events.push(Event::Spawned { label, pid, reason });
                Some(pid)
            }
            Err(errno) => {
                r.fails += 1;
                r.last_exit = Some(-errno);
                let label = r.job.label.clone();
                self.events.push(Event::SpawnFailed { label, errno });
                None
            }
        }
    }

    pub fn job_of_pid(&self, pid: u32) -> Option<usize> {
        self.jobs
            .iter()
            .position(|j| j.as_ref().is_some_and(|j| j.pid == Some(pid)))
    }

    /// Replace a service port whose receive right died with its job.
    fn renew_port<M: Mach>(&mut self, m: &mut M, s: usize) {
        let Some(svc) = self.svcs[s].as_mut() else {
            return;
        };
        // Our name is now a dead name (or still a send right if the port lives on).
        if svc.active {
            m.deallocate(svc.port);
            svc.port = make_port(m).unwrap_or(PORT_NULL);
            svc.active = false;
        }
    }

    /// Process `pid` exited (launchd's `wait4`). Its services' receive rights died with
    /// it: launchd makes new ports, so later look-ups and demand work again. KeepAlive
    /// jobs restart.
    pub fn exited<H: Host>(&mut self, h: &mut H, pid: u32, status: i32) {
        // An app that owned a pid domain: its XPC services go with it.
        if self.has_domain(Domain::Pid(pid)) {
            self.close_domain(h, Domain::Pid(pid));
        }
        let Some(i) = self.job_of_pid(pid) else {
            return;
        };
        for s in 0..self.svcs.len() {
            if self.svcs[s].as_ref().is_some_and(|x| x.job == i) {
                self.renew_port(h, s);
            }
        }
        let r = self.jobs[i].as_mut().unwrap();
        r.pid = None;
        r.last_exit = Some(status);
        if r.checked_in {
            r.fails = 0;
        } else {
            r.fails += 1;
        }
        let label = r.job.label.clone();
        let (keep, d) = (r.job.keep_alive, r.job.domain);
        self.events.push(Event::Exited {
            label: label.clone(),
            pid,
            status,
        });
        if keep && !self.disabled(d, &label) {
            if self.jobs[i].as_ref().unwrap().fails >= MAX_FAILS {
                self.events.push(Event::Throttled { label });
            } else {
                self.start(h, i, "keepalive");
            }
        }
    }

    /// Remove job `i`: stop it (SIGTERM) and drop its ports.
    pub fn unload<H: Host>(&mut self, h: &mut H, i: usize) {
        let Some(r) = self.jobs[i].take() else { return };
        if let Some(pid) = r.pid {
            h.kill(pid, 15);
        }
        for s in 0..self.svcs.len() {
            if self.svcs[s].as_ref().is_some_and(|x| x.job == i) {
                let svc = self.svcs[s].take().unwrap();
                if !svc.active {
                    h.mod_refs(svc.port, RIGHT_RECEIVE, -1);
                }
                h.deallocate(svc.port);
            }
        }
        if let Some(b) = self.bports.iter().position(|b| b.job == Some(i)) {
            let b = self.bports.remove(b);
            h.mod_refs(b.port, RIGHT_RECEIVE, -1);
        }
    }

    /// Unload every job of a domain and drop the domain.
    pub fn close_domain<H: Host>(&mut self, h: &mut H, d: Domain) {
        for i in 0..self.jobs.len() {
            if self.jobs[i].as_ref().is_some_and(|j| j.job.domain == d) {
                self.unload(h, i);
            }
        }
        if let Some(b) = self
            .bports
            .iter()
            .position(|b| b.domain == d && b.job.is_none())
        {
            let b = self.bports.remove(b);
            h.mod_refs(b.port, RIGHT_RECEIVE, -1);
        }
        self.domains.retain(|(x, _)| *x != d);
    }

    /// Drop everything launchd holds.
    pub fn shutdown<H: Host>(&mut self, h: &mut H) {
        let ds: Vec<Domain> = self.domains.iter().map(|(d, _)| *d).collect();
        for d in ds {
            self.close_domain(h, d);
        }
    }

    pub fn live_ports(&self) -> usize {
        self.bports.len() + self.svcs.iter().flatten().count()
    }

    // ------------------------------------------------------------ boot and sessions

    fn load_dir<H: Host, F: Fs>(
        &mut self,
        h: &mut H,
        fs: &mut F,
        dir: &str,
        mut pick: impl FnMut(&plist::Value) -> Result<Option<Domain>, JobError>,
    ) {
        let mut names = fs.list(dir);
        names.sort();
        for n in names.iter().filter(|n| n.ends_with(".plist")) {
            let path = format!("{dir}/{n}");
            let Some(bytes) = fs.read(&path) else {
                continue;
            };
            let r = plist::parse(&bytes)
                .map_err(JobError::Invalid)
                .and_then(|v| {
                    let d = pick(&v)?;
                    d.map(|d| job::from_plist(&v, &path, d)).transpose()
                });
            match r {
                Ok(Some(j)) => {
                    if let Err(e) = self.load(h, j) {
                        self.events.push(Event::LoadFailed {
                            path,
                            why: format!("{e:?}").to_lowercase(),
                        });
                    }
                }
                Ok(None) => {}
                Err(JobError::Invalid(w)) => self.events.push(Event::LoadFailed {
                    path,
                    why: w.to_string(),
                }),
                Err(JobError::Unsupported(w)) => {
                    self.note(h, Event::Unsupported(w.clone()));
                    self.events.push(Event::LoadFailed { path, why: w });
                }
            }
        }
    }

    /// PID 1 start: the system domain and its LaunchDaemons. Returns the system domain's
    /// bootstrap port.
    pub fn boot<H: Host, F: Fs>(&mut self, h: &mut H, fs: &mut F) -> Option<u32> {
        let p = self.open_domain(h, Domain::System, None)?;
        for dir in ["/System/Library/LaunchDaemons", "/Library/LaunchDaemons"] {
            self.load_dir(h, fs, dir, |_| Ok(Some(Domain::System)));
        }
        Some(p)
    }

    /// A user logs in: `user/<uid>` (Background agents) and `gui/<uid>` (Aqua agents).
    /// Returns the gui domain's bootstrap port, the one the session's processes get.
    pub fn login<H: Host, F: Fs>(
        &mut self,
        h: &mut H,
        fs: &mut F,
        uid: u32,
        home: &str,
    ) -> Option<u32> {
        self.open_domain(h, Domain::User(uid), None)?;
        let gui = self.open_domain(h, Domain::Gui(uid), None)?;
        let home_agents = format!("{}/Library/LaunchAgents", home.trim_end_matches('/'));
        for session in ["Background", "Aqua"] {
            for dir in [
                "/System/Library/LaunchAgents",
                "/Library/LaunchAgents",
                home_agents.as_str(),
            ] {
                self.load_dir(h, fs, dir, |v| job::agent_domain(v, uid, session));
            }
        }
        Some(gui)
    }

    /// App `owner` (in domain `parent`) starts: register the XPC services bundled in
    /// `app` (`<app>/Contents/XPCServices/*.xpc`) in `pid/<owner>`.
    pub fn attach_xpc_services<H: Host, F: Fs>(
        &mut self,
        h: &mut H,
        fs: &mut F,
        owner: u32,
        parent: Domain,
        app: &str,
    ) -> usize {
        let dir = format!("{}/Contents/XPCServices", app.trim_end_matches('/'));
        let mut names = fs.list(&dir);
        names.sort();
        let mut n = 0;
        for b in names.iter().filter(|b| b.ends_with(".xpc")) {
            let path = format!("{dir}/{b}");
            let r = fs
                .read(&format!("{path}/Contents/Info.plist"))
                .ok_or(JobError::Invalid("no_info_plist"))
                .and_then(|bytes| plist::parse(&bytes).map_err(JobError::Invalid))
                .and_then(|v| job::from_xpc_bundle(&v, &path, owner, parent));
            match r {
                Ok(j) => {
                    let d = j.domain;
                    if !self.has_domain(d) && self.open_domain(h, d, Some(parent)).is_none() {
                        continue;
                    }
                    match self.load(h, j) {
                        Ok(_) => n += 1,
                        Err(e) => self.events.push(Event::LoadFailed {
                            path,
                            why: format!("{e:?}").to_lowercase(),
                        }),
                    }
                }
                Err(JobError::Invalid(w)) => self.events.push(Event::LoadFailed {
                    path,
                    why: w.to_string(),
                }),
                Err(JobError::Unsupported(w)) => {
                    self.note(h, Event::Unsupported(w.clone()));
                    self.events.push(Event::LoadFailed { path, why: w });
                }
            }
        }
        n
    }

    // ------------------------------------------------------------ the server

    /// One pass: answer every queued bootstrap request, then start jobs whose idle
    /// service ports have demand. Returns how many requests and launches happened.
    pub fn serve<H: Host>(&mut self, h: &mut H) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < self.bports.len() {
            let port = self.bports[i].port;
            loop {
                let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
                let kr = h.msg(
                    &mut buf,
                    RCV_MSG | RCV_TIMEOUT,
                    0,
                    (MAX_MSG + TRAILER_SIZE) as u32,
                    port,
                    0,
                );
                if kr != MSG_SUCCESS {
                    break;
                }
                n += 1;
                self.answer(h, i, &buf);
                if i >= self.bports.len() || self.bports[i].port != port {
                    break;
                }
            }
            i += 1;
        }
        n + self.demand(h)
    }

    /// Start every enabled, idle job with a message queued on one of its idle services.
    pub fn demand<H: Host>(&mut self, h: &mut H) -> usize {
        let mut n = 0;
        for s in 0..self.svcs.len() {
            let Some(svc) = self.svcs[s].as_ref() else {
                continue;
            };
            let (j, port, active) = (svc.job, svc.port, svc.active);
            let Some(r) = self.jobs[j].as_ref() else {
                continue;
            };
            if active || r.pid.is_some() || port == PORT_NULL {
                continue;
            }
            let (d, label) = (r.job.domain, r.job.label.clone());
            if self.disabled(d, &label) || !h.pending(port) {
                continue;
            }
            if r.fails >= MAX_FAILS {
                if !matches!(self.events.last(), Some(Event::Throttled { label: l }) if *l == label)
                {
                    self.events.push(Event::Throttled { label });
                }
                continue;
            }
            if self.start(h, j, "demand").is_some() {
                n += 1;
            }
        }
        n
    }

    fn answer<H: Host>(&mut self, h: &mut H, bi: usize, buf: &[u8]) {
        let req = Request::parse(buf);
        if !req.ok || !req.can_reply() {
            release(h, req.rights().as_slice());
            return;
        }
        let mut out = [0u8; MAX_MSG];
        let (len, commit) = self.route(h, bi, &req, &mut out);
        let kr = h.msg(
            &mut out,
            SEND_MSG | SEND_TIMEOUT,
            len as u32,
            0,
            PORT_NULL,
            0,
        );
        release(h, req.desc_rights().as_slice());
        if kr != MSG_SUCCESS {
            release(h, &[req.reply]);
            return;
        }
        if let Some((s, j)) = commit {
            let svc = self.svcs[s].as_mut().unwrap();
            svc.active = true;
            svc.ever_active = true;
            if let Some(r) = self.jobs[j].as_mut() {
                r.checked_in = true;
                r.fails = 0;
            }
        }
    }

    fn unsupported<H: Host>(&mut self, h: &mut H, what: String) {
        self.note(h, Event::Unsupported(what));
    }

    /// Returns the reply length in `out` and, for a check-in, (service, job) to commit
    /// once the reply (which moves the receive right) was delivered.
    fn route<H: Host>(
        &mut self,
        h: &mut H,
        bi: usize,
        req: &Request,
        out: &mut [u8; MAX_MSG],
    ) -> (usize, Option<(usize, usize)>) {
        let (domain, caller) = (self.bports[bi].domain, self.bports[bi].job);
        if req.local_ty != PORT_SEND {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        }
        let want = match req.id {
            CHECK_IN2 => CHECK_IN2_REQ,
            LOOK_UP2 => LOOK_UP2_REQ,
            XPC_PIPE_MSGH_ID => {
                self.unsupported(h, "ld_xpc_pipe".into());
                return (error_reply(out, req, MIG_BAD_ID), None);
            }
            id => {
                let what = usize::try_from(id - JOB_SUBSYSTEM)
                    .ok()
                    .and_then(|k| JOB_ROUTINES.get(k).copied().flatten())
                    .map(|n| format!("ld_{n}"))
                    .unwrap_or_else(|| format!("ld_msgid_{}", id as u32));
                self.unsupported(h, what);
                return (error_reply(out, req, MIG_BAD_ID), None);
            }
        };
        if req.complex || HEADER_SIZE + req.body.len() != want {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        }
        let mut rd = Reader::new(req.body);
        if !rd.ndr() {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        }
        let Some(name) = rd.take(NAME_LEN).and_then(c_string) else {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        };
        let sname = String::from_utf8_lossy(name).into_owned();
        if req.id == CHECK_IN2 {
            let Some(flags) = rd.u64().filter(|_| rd.done()) else {
                return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
            };
            let (code, commit) = self.check_in(h, domain, caller, name, flags);
            let label = caller
                .and_then(|j| self.jobs[j].as_ref())
                .map(|r| r.job.label.clone())
                .unwrap_or_default();
            self.events.push(Event::CheckIn {
                label,
                service: sname,
                code,
            });
            return match commit {
                Some((s, _)) => {
                    let mut tail = [0u8; 8 + UUID_LEN];
                    tail[..8].copy_from_slice(&NDR);
                    let port = self.svcs[s].as_ref().unwrap().port;
                    (port_reply(out, req, port, MOVE_RECEIVE, &tail), commit)
                }
                None => (error_reply(out, req, code), None),
            };
        }
        let (Some(pid), Some(instance), Some(flags)) = (rd.u32(), rd.take(UUID_LEN), rd.u64())
        else {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        };
        if !rd.done() {
            return (error_reply(out, req, MIG_BAD_ARGUMENTS), None);
        }
        let code = self.look_up(h, domain, caller, name, pid, instance, flags);
        self.events.push(Event::LookUp {
            domain,
            service: sname,
            code: code.err().unwrap_or(0),
        });
        match code {
            Ok(port) => (port_reply(out, req, port, COPY_SEND, &[]), None),
            Err(c) => (error_reply(out, req, c), None),
        }
    }

    fn check_in<H: Host>(
        &mut self,
        h: &mut H,
        domain: Domain,
        caller: Option<usize>,
        name: &[u8],
        flags: u64,
    ) -> (i32, Option<(usize, usize)>) {
        if flags & !BOOTSTRAP_STRICT_CHECKIN != 0 {
            self.unsupported(h, "ld_check_in_flags".into());
            return (BOOTSTRAP_NOT_PRIVILEGED, None);
        }
        // launchd-842 looks only in the caller's own domain for a check-in.
        let Some(s) = self.find_svc(domain, name) else {
            if flags & BOOTSTRAP_STRICT_CHECKIN == 0 {
                // launchd-842 would create an undeclared service on the fly.
                self.unsupported(h, "ld_dynamic_check_in".into());
            }
            return (BOOTSTRAP_UNKNOWN_SERVICE, None);
        };
        let svc = self.svcs[s].as_ref().unwrap();
        if caller != Some(svc.job) {
            return (BOOTSTRAP_NOT_PRIVILEGED, None);
        }
        if svc.active {
            return (BOOTSTRAP_SERVICE_ACTIVE, None);
        }
        if svc.port == PORT_NULL {
            return (BOOTSTRAP_NO_MEMORY, None);
        }
        (0, Some((s, svc.job)))
    }

    #[allow(clippy::too_many_arguments)]
    fn look_up<H: Host>(
        &mut self,
        h: &mut H,
        domain: Domain,
        caller: Option<usize>,
        name: &[u8],
        pid: u32,
        instance: &[u8],
        flags: u64,
    ) -> Result<u32, i32> {
        if pid != 0 || flags & BOOTSTRAP_PER_PID_SERVICE != 0 {
            self.unsupported(h, "ld_look_up_per_pid".into());
            return Err(BOOTSTRAP_NOT_PRIVILEGED);
        }
        if flags & BOOTSTRAP_SPECIFIC_INSTANCE != 0 || instance.iter().any(|&c| c != 0) {
            self.unsupported(h, "ld_look_up_instance".into());
            return Err(BOOTSTRAP_UNKNOWN_SERVICE);
        }
        if flags & !(BOOTSTRAP_STRICT_LOOKUP | BOOTSTRAP_PRIVILEGED_SERVER) != 0 {
            self.unsupported(h, "ld_look_up_flags".into());
            return Err(MIG_BAD_ARGUMENTS);
        }
        // A job also sees its own pid domain (the XPC services of its bundle).
        let mut order = Vec::new();
        if let Some(p) = caller
            .and_then(|j| self.jobs[j].as_ref())
            .and_then(|r| r.pid)
        {
            if self.has_domain(Domain::Pid(p)) {
                order.extend(self.chain(Domain::Pid(p)));
            }
        }
        for d in self.chain(domain) {
            if !order.contains(&d) {
                order.push(d);
            }
        }
        let Some(s) = order.iter().find_map(|d| self.find_svc(*d, name)) else {
            return Err(BOOTSTRAP_UNKNOWN_SERVICE);
        };
        let svc = self.svcs[s].as_ref().unwrap();
        let (j, hidden) = (svc.job, svc.hide && !svc.active);
        let r = self.jobs[j].as_ref().unwrap();
        if hidden || self.disabled(r.job.domain, &r.job.label.clone()) {
            return Err(BOOTSTRAP_UNKNOWN_SERVICE);
        }
        // The job died and nobody told us yet: its port is dead; make a fresh one.
        if svc.active && h.mod_refs(svc.port, RIGHT_DEAD_NAME, 0) == KERN_SUCCESS as u32 {
            self.renew_port(h, s);
        }
        let port = self.svcs[s].as_ref().unwrap().port;
        if port == PORT_NULL {
            return Err(BOOTSTRAP_NO_MEMORY);
        }
        Ok(port)
    }
}
