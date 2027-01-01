//! SMAppService and SMLoginItemSetEnabled.
//!
//! Every operation reads the registration store, acts, and writes it back before it
//! returns, so any process (or a later session) sees the same registrations. Launchd state
//! is derived: [`ServiceManagement::login`] and [`ServiceManagement::boot`] replay approved
//! registrations into `gui/<uid>` and `system`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::iface::{Bundle, Bundles, Domain, Fs, JobSpec, LaunchdError, LaunchdJobs, Trap};
use crate::plist;
use crate::store::{self, Kind, Record};
use crate::symbols;

/// Where the registration store lives on the guest file system (project choice).
pub const DB_PATH: &str = "/private/var/db/tirol/ServiceManagement/registrations.v0";

/// `SMAppService.Status` raw values (public SDK documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotRegistered = 0,
    Enabled = 1,
    RequiresApproval = 2,
    NotFound = 3,
}

/// Errors. `code()` gives the `kSMError*` value in the ServiceManagement error domain
/// (public SMErrors.h numbering); `Unsupported` has none because it traps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmError {
    InternalFailure,
    JobNotFound,
    ServiceUnavailable,
    JobPlistNotFound,
    InvalidPlist,
    AlreadyRegistered,
    /// Outside the implemented set; a `T0 UNSUPPORTED` record was emitted.
    Unsupported,
}

impl SmError {
    pub fn code(self) -> Option<i64> {
        Some(match self {
            SmError::InternalFailure => 2,
            SmError::JobNotFound => 6,
            SmError::ServiceUnavailable => 7,
            SmError::JobPlistNotFound => 8,
            SmError::InvalidPlist => 10,
            SmError::AlreadyRegistered => 12,
            SmError::Unsupported => return None,
        })
    }
}

/// An `SMAppService` instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Service {
    /// `+mainAppService`
    MainApp,
    /// `+loginItemServiceWithIdentifier:` (bundle id of an app in Contents/Library/LoginItems)
    LoginItem(String),
    /// `+agentServiceWithPlistName:` (file name in Contents/Library/LaunchAgents)
    Agent(String),
    /// `+daemonServiceWithPlistName:` (file name in Contents/Library/LaunchDaemons)
    Daemon(String),
}

impl Service {
    fn kind(&self) -> Kind {
        match self {
            Service::MainApp => Kind::MainApp,
            Service::LoginItem(_) => Kind::LoginItem,
            Service::Agent(_) => Kind::Agent,
            Service::Daemon(_) => Kind::Daemon,
        }
    }
    fn name(&self) -> &str {
        match self {
            Service::MainApp => "",
            Service::LoginItem(n) | Service::Agent(n) | Service::Daemon(n) => n,
        }
    }
}

/// Result of replaying registrations into launchd.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Replay {
    pub loaded: usize,
    pub already: usize,
    pub failed: usize,
}

pub struct ServiceManagement<'a> {
    uid: u32,
    launch: u32,
    bundles: &'a dyn Bundles,
    launchd: &'a mut dyn LaunchdJobs,
    fs: &'a mut dyn Fs,
    trap: &'a mut dyn Trap,
}

fn domain_of(r: &Record) -> Domain {
    if r.kind == Kind::Daemon {
        Domain::System
    } else {
        Domain::Gui(r.uid)
    }
}

fn job_of(r: &Record) -> JobSpec {
    JobSpec {
        domain: domain_of(r),
        label: r.label.clone(),
        program: r.program.clone(),
        arguments: r.arguments.clone(),
        run_at_load: r.run_at_load,
    }
}

fn safe_component(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && s != "." && s != ".." && !s.contains(['/', '\0'])
}

fn safe_relative(s: &str) -> bool {
    !s.starts_with('/') && s.split('/').all(safe_component)
}

impl<'a> ServiceManagement<'a> {
    /// A client in the process with launch number `launch`, running as `uid`.
    pub fn new(
        uid: u32,
        launch: u32,
        bundles: &'a dyn Bundles,
        launchd: &'a mut dyn LaunchdJobs,
        fs: &'a mut dyn Fs,
        trap: &'a mut dyn Trap,
    ) -> Self {
        ServiceManagement {
            uid,
            launch,
            bundles,
            launchd,
            fs,
            trap,
        }
    }

    /// Gate for every exported entry point. Implemented symbols pass; anything else emits
    /// `T0 UNSUPPORTED <launch> sm_<name>` and fails.
    pub fn call(&mut self, symbol: &str) -> Result<(), SmError> {
        if symbols::is_implemented(symbol) {
            return Ok(());
        }
        let line = symbols::trap_line(self.launch, symbol);
        self.trap.record(&line);
        Err(SmError::Unsupported)
    }

    fn load_db(&self) -> Result<Vec<Record>, SmError> {
        match self.fs.read(DB_PATH) {
            None => Ok(Vec::new()),
            Some(b) => store::decode(&b).map_err(|_| SmError::InternalFailure),
        }
    }

    fn save_db(&mut self, db: &[Record]) -> Result<(), SmError> {
        let bytes = store::encode(db).map_err(|_| SmError::InternalFailure)?;
        self.fs
            .write(DB_PATH, &bytes)
            .map_err(|_| SmError::InternalFailure)
    }

    fn main_bundle(&self) -> Result<Bundle, SmError> {
        self.bundles
            .main_bundle()
            .ok_or(SmError::ServiceUnavailable)
    }

    /// Resolve a service against the caller's bundle into a record (not yet stored).
    fn resolve(&self, svc: &Service, kind: Kind) -> Result<Record, SmError> {
        let main = self.main_bundle()?;
        let mut rec = Record {
            uid: self.uid,
            kind,
            approved: kind != Kind::Daemon,
            run_at_load: true,
            owner: main.id.clone(),
            name: svc.name().to_string(),
            label: String::new(),
            program: String::new(),
            arguments: Vec::new(),
        };
        match svc {
            Service::MainApp => {
                rec.label = main.id.clone();
                rec.program = main.executable_path();
            }
            Service::LoginItem(id) => {
                if !safe_component(id) {
                    return Err(SmError::JobNotFound);
                }
                let dir = format!("{}/Contents/Library/LoginItems", main.path);
                let item = self
                    .bundles
                    .list(&dir)
                    .into_iter()
                    .filter(|e| e.ends_with(".app") && safe_component(e))
                    .filter_map(|e| self.bundles.bundle_at(&format!("{}/{}", dir, e)))
                    .find(|b| b.id == *id)
                    .ok_or(SmError::JobNotFound)?;
                rec.label = item.id.clone();
                rec.program = item.executable_path();
            }
            Service::Agent(name) | Service::Daemon(name) => {
                let sub = if kind == Kind::Daemon {
                    "LaunchDaemons"
                } else {
                    "LaunchAgents"
                };
                if !safe_component(name) || !name.ends_with(".plist") {
                    return Err(SmError::JobPlistNotFound);
                }
                let path = format!("{}/Contents/Library/{}/{}", main.path, sub, name);
                let bytes = self.bundles.read(&path).ok_or(SmError::JobPlistNotFound)?;
                let v = plist::parse(&bytes).map_err(|_| SmError::InvalidPlist)?;
                job_fields(&v, &main, &mut rec)?;
            }
        }
        Ok(rec)
    }

    fn find(db: &[Record], uid: u32, kind: Kind, owner: &str, name: &str) -> Option<usize> {
        db.iter()
            .position(|r| r.uid == uid && r.kind == kind && r.owner == owner && r.name == name)
    }

    /// `SMAppService.status`.
    pub fn status(&mut self, svc: &Service) -> Result<Status, SmError> {
        self.call("SMAppService.status")?;
        let rec = match self.resolve(svc, svc.kind()) {
            Ok(r) => r,
            Err(SmError::InternalFailure) => return Err(SmError::InternalFailure),
            Err(_) => return Ok(Status::NotFound),
        };
        let db = self.load_db()?;
        Ok(
            match Self::find(&db, rec.uid, rec.kind, &rec.owner, &rec.name) {
                None => Status::NotRegistered,
                Some(i) if db[i].approved => Status::Enabled,
                Some(_) => Status::RequiresApproval,
            },
        )
    }

    /// `-[SMAppService registerAndReturnError:]`.
    pub fn register(&mut self, svc: &Service) -> Result<(), SmError> {
        self.call("SMAppService.registerAndReturnError:")?;
        self.register_kind(svc, svc.kind())
    }

    fn register_kind(&mut self, svc: &Service, kind: Kind) -> Result<(), SmError> {
        let rec = self.resolve(svc, kind)?;
        let mut db = self.load_db()?;
        let dom = domain_of(&rec);
        if Self::find(&db, rec.uid, rec.kind, &rec.owner, &rec.name).is_some()
            || db
                .iter()
                .any(|r| domain_of(r) == dom && r.label == rec.label)
        {
            return Err(SmError::AlreadyRegistered);
        }
        let job = job_of(&rec);
        let approved = rec.approved;
        db.push(rec);
        self.save_db(&db)?;
        if approved {
            match self.launchd.load(&job) {
                // No session open yet: loaded at the next login.
                Ok(()) | Err(LaunchdError::NoDomain) => {}
                Err(_) => {
                    db.pop();
                    self.save_db(&db)?;
                    return Err(SmError::InternalFailure);
                }
            }
        }
        Ok(())
    }

    /// `-[SMAppService unregisterAndReturnError:]`.
    pub fn unregister(&mut self, svc: &Service) -> Result<(), SmError> {
        self.call("SMAppService.unregisterAndReturnError:")?;
        self.unregister_kind(svc.kind(), svc.name())
    }

    fn unregister_kind(&mut self, kind: Kind, name: &str) -> Result<(), SmError> {
        let owner = self.main_bundle()?.id;
        let mut db = self.load_db()?;
        let i = Self::find(&db, self.uid, kind, &owner, name).ok_or(SmError::JobNotFound)?;
        let dom = domain_of(&db[i]);
        if self.launchd.loaded(dom, &db[i].label) {
            self.launchd
                .unload(dom, &db[i].label)
                .map_err(|_| SmError::InternalFailure)?;
        }
        db.remove(i);
        self.save_db(&db)
    }

    /// User approval of a daemon, the role of the Login Items pane in System Settings.
    /// Not part of the ServiceManagement API; called by the trusted settings host.
    pub fn approve(&mut self, svc: &Service) -> Result<(), SmError> {
        let owner = self.main_bundle()?.id;
        let mut db = self.load_db()?;
        let i = Self::find(&db, self.uid, svc.kind(), &owner, svc.name())
            .ok_or(SmError::JobNotFound)?;
        if db[i].approved {
            return Ok(());
        }
        db[i].approved = true;
        self.save_db(&db)?;
        match self.launchd.load(&job_of(&db[i])) {
            Ok(()) | Err(LaunchdError::Exists) | Err(LaunchdError::NoDomain) => Ok(()),
            Err(_) => Err(SmError::InternalFailure),
        }
    }

    /// Legacy `SMLoginItemSetEnabled(identifier, enabled)`.
    pub fn login_item_set_enabled(&mut self, identifier: &str, enabled: bool) -> bool {
        if self.call("SMLoginItemSetEnabled").is_err() {
            return false;
        }
        let svc = Service::LoginItem(identifier.to_string());
        let r = if enabled {
            match self.register_kind(&svc, Kind::Legacy) {
                Err(SmError::AlreadyRegistered) => self.legacy_present(identifier),
                r => r,
            }
        } else {
            match self.unregister_kind(Kind::Legacy, identifier) {
                Err(SmError::JobNotFound) => Ok(()),
                r => r,
            }
        };
        r.is_ok()
    }

    /// Enabling an already-enabled legacy item succeeds; a label clash with another
    /// registration does not.
    fn legacy_present(&self, identifier: &str) -> Result<(), SmError> {
        let owner = self.main_bundle()?.id;
        let db = self.load_db()?;
        Self::find(&db, self.uid, Kind::Legacy, &owner, identifier)
            .map(|_| ())
            .ok_or(SmError::AlreadyRegistered)
    }

    /// Session start for `uid`: load its approved login items, main app and agents into
    /// `gui/<uid>`. Called by the login path after launchd opens the domain.
    pub fn login(&mut self) -> Result<Replay, SmError> {
        let uid = self.uid;
        self.replay(|r| r.uid == uid && r.kind != Kind::Daemon)
    }

    /// Boot: load every approved daemon into `system`.
    pub fn boot(&mut self) -> Result<Replay, SmError> {
        self.replay(|r| r.kind == Kind::Daemon)
    }

    fn replay(&mut self, pick: impl Fn(&Record) -> bool) -> Result<Replay, SmError> {
        let db = self.load_db()?;
        let mut out = Replay::default();
        for r in db.iter().filter(|r| r.approved && pick(r)) {
            match self.launchd.load(&job_of(r)) {
                Ok(()) => out.loaded += 1,
                Err(LaunchdError::Exists) => out.already += 1,
                Err(_) => out.failed += 1,
            }
        }
        Ok(out)
    }
}

/// Label, program, arguments and RunAtLoad from a job plist.
fn job_fields(v: &plist::Value, main: &Bundle, rec: &mut Record) -> Result<(), SmError> {
    if !matches!(v, plist::Value::Dict(_)) {
        return Err(SmError::InvalidPlist);
    }
    let label = v
        .get("Label")
        .and_then(|l| l.as_str())
        .filter(|l| safe_component(l))
        .ok_or(SmError::InvalidPlist)?;
    let args = match v.get("ProgramArguments") {
        None => Vec::new(),
        Some(a) => a
            .as_array()
            .ok_or(SmError::InvalidPlist)?
            .iter()
            .map(|x| x.as_str().map(|s| s.to_string()))
            .collect::<Option<Vec<_>>>()
            .ok_or(SmError::InvalidPlist)?,
    };
    let program = if let Some(bp) = v.get("BundleProgram") {
        let bp = bp.as_str().ok_or(SmError::InvalidPlist)?;
        if !safe_relative(bp) {
            return Err(SmError::InvalidPlist);
        }
        format!("{}/{}", main.path, bp)
    } else if let Some(p) = v.get("Program") {
        p.as_str().ok_or(SmError::InvalidPlist)?.to_string()
    } else {
        args.first().cloned().ok_or(SmError::InvalidPlist)?
    };
    if !program.starts_with('/') {
        return Err(SmError::InvalidPlist);
    }
    rec.run_at_load = match v.get("RunAtLoad") {
        None => false,
        Some(b) => b.as_bool().ok_or(SmError::InvalidPlist)?,
    };
    rec.label = label.to_string();
    rec.program = program;
    rec.arguments = args;
    Ok(())
}
