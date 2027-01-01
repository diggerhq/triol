//! Domains and job descriptions: a launchd.plist(5) dictionary or an XPC service bundle's
//! Info.plist turned into a `Job`.
//!
//! Keys launchd would honour but this implementation does not are *refused* with a
//! `[0-9a-z_]` name for `T0 UNSUPPORTED` (never silently ignored, so a job never runs
//! with a different meaning than on the Mac). Keys that only tune scheduling or logging
//! are accepted and listed in `Job::ignored`. Unknown keys are ignored, as launchd does.
use crate::plist::Value;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A launchd domain (the `launchctl` domain-target forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Domain {
    System,
    /// Per-user background domain, `user/<uid>`.
    User(u32),
    /// Per-user login-session (Aqua) domain, `gui/<uid>`.
    Gui(u32),
    /// A process's private domain: its bundled XPC services, `pid/<pid>`.
    Pid(u32),
}

impl Domain {
    pub fn parse(s: &str) -> Option<Domain> {
        if s == "system" {
            return Some(Domain::System);
        }
        let (kind, n) = s.split_once('/')?;
        let n: u32 = n.parse().ok()?;
        match kind {
            "user" => Some(Domain::User(n)),
            "gui" => Some(Domain::Gui(n)),
            "pid" => Some(Domain::Pid(n)),
            _ => None,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Domain::System => "system".to_string(),
            Domain::User(u) => format!("user/{u}"),
            Domain::Gui(u) => format!("gui/{u}"),
            Domain::Pid(p) => format!("pid/{p}"),
        }
    }
}

/// Split a service target `<domain>/<label>` (`system/x`, `gui/501/x`).
pub fn parse_service_target(s: &str) -> Option<(Domain, &str)> {
    if let Some(l) = s.strip_prefix("system/") {
        return (!l.is_empty()).then_some((Domain::System, l));
    }
    let mut it = s.splitn(3, '/');
    let (k, n, l) = (it.next()?, it.next()?, it.next()?);
    if l.is_empty() {
        return None;
    }
    let d = Domain::parse(&format!("{k}/{n}"))?;
    Some((d, l))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachService {
    pub name: String,
    /// `HideUntilCheckIn`: look-ups fail until the job has checked in once.
    pub hide_until_check_in: bool,
    /// `ResetAtClose`: accepted and recorded; needs port-destroyed notifications (F04).
    pub reset_at_close: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A launchd.plist at this path.
    Plist(String),
    /// An XPC service bundle at this path, owned by process `pid`.
    XpcBundle { path: String, owner: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub label: String,
    /// The file to execute: `Program`, else `ProgramArguments[0]`.
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<String>,
    pub user: Option<String>,
    pub services: Vec<MachService>,
    pub run_at_load: bool,
    pub keep_alive: bool,
    pub disabled: bool,
    pub domain: Domain,
    pub origin: Origin,
    /// Accepted keys with no effect in this implementation.
    pub ignored: Vec<String>,
}

/// Why a description could not become a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    /// Malformed: launchd refuses to load it (`launchctl bootstrap` error 5 or 22).
    Invalid(&'static str),
    /// Valid for launchd but uses something not implemented: the `T0 UNSUPPORTED` name.
    Unsupported(String),
}

/// Keys accepted with no behaviour here (scheduling, logging and resource hints).
const IGNORED: &[&str] = &[
    "ProcessType",
    "EnableTransactions",
    "EnablePressuredExit",
    "POSIXSpawnType",
    "ThrottleInterval",
    "ExitTimeOut",
    "TimeOut",
    "Nice",
    "LowPriorityIO",
    "LowPriorityBackgroundIO",
    "AssociatedBundleIdentifiers",
    "AbandonProcessGroup",
    "Debug",
    "WaitForDebugger",
    "StandardInPath",
    "StandardOutPath",
    "StandardErrorPath",
    "Umask",
    "GroupName",
    "InitGroups",
    "LegacyTimers",
    "MaterializeDatalessFiles",
    "ServiceDescription",
    "OnDemand",
];

/// Keys launchd honours that this implementation refuses.
const REFUSED: &[(&str, &str)] = &[
    ("StartInterval", "ld_startinterval"),
    ("StartCalendarInterval", "ld_startcalendarinterval"),
    ("WatchPaths", "ld_watchpaths"),
    ("QueueDirectories", "ld_queuedirectories"),
    ("StartOnMount", "ld_startonmount"),
    ("Sockets", "ld_sockets"),
    ("LaunchEvents", "ld_launchevents"),
    ("inetdCompatibility", "ld_inetdcompatibility"),
    ("SoftResourceLimits", "ld_softresourcelimits"),
    ("HardResourceLimits", "ld_hardresourcelimits"),
    ("RootDirectory", "ld_rootdirectory"),
    ("SessionCreate", "ld_sessioncreate"),
    ("BundleProgram", "ld_bundleprogram"),
    ("LimitLoadToHosts", "ld_limitloadtohosts"),
    ("LimitLoadFromHosts", "ld_limitloadfromhosts"),
    ("LimitLoadToHardware", "ld_limitloadtohardware"),
    ("LimitLoadFromHardware", "ld_limitloadfromhardware"),
    ("EnableGlobbing", "ld_enableglobbing"),
];

fn string_list(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|x| x.as_str().map(String::from))
        .collect()
}

/// Build a job from a launchd.plist dictionary found at `path`, to be loaded into
/// `domain` (from the directory it came from or the `launchctl bootstrap` argument).
pub fn from_plist(v: &Value, path: &str, domain: Domain) -> Result<Job, JobError> {
    let d = v.as_dict().ok_or(JobError::Invalid("not_a_dict"))?;
    let label = v
        .get("Label")
        .and_then(Value::as_str)
        .filter(|l| !l.is_empty())
        .ok_or(JobError::Invalid("no_label"))?;
    for (k, what) in REFUSED {
        if v.get(k).is_some() {
            return Err(JobError::Unsupported(String::from(*what)));
        }
    }
    let args = match v.get("ProgramArguments") {
        Some(a) => string_list(a).ok_or(JobError::Invalid("bad_program_arguments"))?,
        None => Vec::new(),
    };
    let program = match v.get("Program") {
        Some(p) => String::from(p.as_str().ok_or(JobError::Invalid("bad_program"))?),
        None => args
            .first()
            .cloned()
            .ok_or(JobError::Invalid("no_program"))?,
    };
    if program.is_empty() {
        return Err(JobError::Invalid("no_program"));
    }
    let mut services = Vec::new();
    if let Some(ms) = v.get("MachServices") {
        let ms = ms.as_dict().ok_or(JobError::Invalid("bad_machservices"))?;
        for (name, opt) in ms {
            if name.is_empty() || name.len() > 127 || name.contains('\0') {
                return Err(JobError::Invalid("bad_service_name"));
            }
            let mut s = MachService {
                name: name.clone(),
                hide_until_check_in: false,
                reset_at_close: false,
            };
            match opt {
                Value::Bool(true) => {}
                // `false` declares nothing.
                Value::Bool(false) => continue,
                Value::Dict(o) => {
                    for (k, x) in o {
                        let b = x
                            .as_bool()
                            .ok_or(JobError::Invalid("bad_machservice_option"))?;
                        match k.as_str() {
                            "HideUntilCheckIn" => s.hide_until_check_in = b,
                            "ResetAtClose" => s.reset_at_close = b,
                            "DrainMessagesOnCrash" | "DrainMessagesAfterFailedInit" => {
                                return Err(JobError::Unsupported("ld_drainmessages".into()))
                            }
                            _ => {}
                        }
                    }
                }
                _ => return Err(JobError::Invalid("bad_machservice_option")),
            }
            services.push(s);
        }
    }
    let bool_key = |k: &str| -> Result<bool, JobError> {
        match v.get(k) {
            None => Ok(false),
            Some(x) => x.as_bool().ok_or(JobError::Invalid("bad_bool")),
        }
    };
    let keep_alive = match v.get("KeepAlive") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Dict(_)) => return Err(JobError::Unsupported("ld_keepalive_dict".into())),
        Some(_) => return Err(JobError::Invalid("bad_keepalive")),
    };
    let mut env = Vec::new();
    if let Some(e) = v.get("EnvironmentVariables") {
        for (k, x) in e.as_dict().ok_or(JobError::Invalid("bad_environment"))? {
            env.push((
                k.clone(),
                String::from(x.as_str().ok_or(JobError::Invalid("bad_environment"))?),
            ));
        }
    }
    let text = |k: &str| -> Result<Option<String>, JobError> {
        match v.get(k) {
            None => Ok(None),
            Some(x) => Ok(Some(String::from(
                x.as_str().ok_or(JobError::Invalid("bad_string"))?,
            ))),
        }
    };
    let ignored = d
        .iter()
        .filter(|(k, _)| IGNORED.contains(&k.as_str()))
        .map(|(k, _)| k.clone())
        .collect();
    Ok(Job {
        label: String::from(label),
        program,
        args,
        env,
        cwd: text("WorkingDirectory")?,
        user: text("UserName")?,
        services,
        run_at_load: bool_key("RunAtLoad")?,
        keep_alive,
        disabled: bool_key("Disabled")?,
        domain,
        origin: Origin::Plist(String::from(path)),
        ignored,
    })
}

/// Which per-user domain a LaunchAgent belongs in (`LimitLoadToSessionType`, default
/// `Aqua`). None: the agent does not load for this session type.
pub fn agent_domain(v: &Value, uid: u32, session: &str) -> Result<Option<Domain>, JobError> {
    let types: Vec<String> = match v.get("LimitLoadToSessionType") {
        None => alloc::vec![String::from("Aqua")],
        Some(Value::String(s)) => alloc::vec![s.clone()],
        Some(a) => string_list(a).ok_or(JobError::Invalid("bad_session_type"))?,
    };
    for t in &types {
        if !matches!(t.as_str(), "Aqua" | "Background") {
            // LoginWindow, StandardIO, System: not modelled.
            return Err(JobError::Unsupported("ld_session_type".into()));
        }
    }
    if !types.iter().any(|t| t == session) {
        return Ok(None);
    }
    Ok(Some(match session {
        "Aqua" => Domain::Gui(uid),
        _ => Domain::User(uid),
    }))
}

/// An XPC service bundle `path` (`…/Contents/XPCServices/<name>.xpc`) with the bytes of
/// its `Contents/Info.plist`, bundled in the app that runs as `owner`, whose own
/// domain is `parent` (used for `ServiceType` User).
pub fn from_xpc_bundle(
    info: &Value,
    path: &str,
    owner: u32,
    parent: Domain,
) -> Result<Job, JobError> {
    let id = info
        .get("CFBundleIdentifier")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 127)
        .ok_or(JobError::Invalid("no_bundle_identifier"))?;
    let exe = info
        .get("CFBundleExecutable")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && !s.contains('/'))
        .ok_or(JobError::Invalid("no_bundle_executable"))?;
    if info
        .get("CFBundlePackageType")
        .and_then(Value::as_str)
        .is_some_and(|t| t != "XPC!")
    {
        return Err(JobError::Invalid("not_an_xpc_bundle"));
    }
    let xs = info.get("XPCService");
    let service_type = xs
        .and_then(|x| x.get("ServiceType"))
        .and_then(Value::as_str)
        .unwrap_or("Application");
    let domain = match service_type {
        "Application" => Domain::Pid(owner),
        "User" => match parent {
            Domain::Gui(u) | Domain::User(u) => Domain::Gui(u),
            _ => return Err(JobError::Invalid("user_service_outside_session")),
        },
        _ => return Err(JobError::Unsupported("xpc_service_type".into())),
    };
    if let Some(x) = xs {
        if x.get("JoinExistingSession").and_then(Value::as_bool) == Some(true) {
            return Err(JobError::Unsupported("xpc_joinexistingsession".into()));
        }
    }
    let program = format!("{}/Contents/MacOS/{}", path.trim_end_matches('/'), exe);
    let mut env = Vec::new();
    if let Some(e) = xs
        .and_then(|x| x.get("EnvironmentVariables"))
        .and_then(Value::as_dict)
    {
        for (k, x) in e {
            if let Some(s) = x.as_str() {
                env.push((k.clone(), String::from(s)));
            }
        }
    }
    Ok(Job {
        label: String::from(id),
        program: program.clone(),
        args: alloc::vec![program],
        env,
        cwd: None,
        user: None,
        services: alloc::vec![MachService {
            name: String::from(id),
            hide_until_check_in: false,
            reset_at_close: false,
        }],
        run_at_load: false,
        keep_alive: false,
        disabled: false,
        domain,
        origin: Origin::XpcBundle {
            path: String::from(path),
            owner,
        },
        ignored: Vec::new(),
    })
}
