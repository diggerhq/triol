//! Test-only stand-ins for Y04 bundle lookup, Y01 launchd job control, the guest file
//! system and the trusted-runtime trap sink. Not product code; see README "Stubs".
#![allow(dead_code)]

use std::collections::BTreeMap;
use tirol_servicemanagement::iface::FsError;
use tirol_servicemanagement::{
    Bundle, Bundles, Domain, Fs, JobSpec, LaunchdError, LaunchdJobs, Trap,
};

pub const APP: &str = "/Applications/Example.app";
pub const APP_ID: &str = "org.example.app";
pub const HELPER_ID: &str = "org.example.helper";
pub const AGENT_PLIST: &str = "org.example.agent.plist";
pub const AGENT_LABEL: &str = "org.example.agent";
pub const DAEMON_PLIST: &str = "org.example.daemon.plist";
pub const DAEMON_LABEL: &str = "org.example.daemon";
pub const UID: u32 = 501;

/// Y04 stand-in: validated bundles by path plus a file map.
#[derive(Default)]
pub struct FakeBundles {
    pub main: Option<String>,
    pub bundles: BTreeMap<String, Bundle>,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Bundles for FakeBundles {
    fn main_bundle(&self) -> Option<Bundle> {
        self.bundles.get(self.main.as_ref()?).cloned()
    }
    fn bundle_at(&self, path: &str) -> Option<Bundle> {
        self.bundles.get(path).cloned()
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{}/", dir);
        let mut out: Vec<String> = self
            .bundles
            .keys()
            .chain(self.files.keys())
            .filter_map(|p| p.strip_prefix(&prefix))
            .map(|rest| rest.split('/').next().unwrap().to_string())
            .collect();
        out.sort();
        out.dedup();
        out
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
}

pub fn job_plist(label: &str, bundle_program: &str, run_at_load: bool) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{label}</string>\n\
         \t<key>BundleProgram</key>\n\t<string>{bundle_program}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array><string>{bundle_program}</string><string>--serve</string></array>\n\
         \t<key>RunAtLoad</key>\n\t<{}/>\n\
         </dict>\n</plist>\n",
        if run_at_load { "true" } else { "false" }
    )
    .into_bytes()
}

/// The guest app fixture: main app with one login item, one agent and one daemon.
pub fn example_app() -> FakeBundles {
    let mut b = FakeBundles::default();
    let helper = format!("{APP}/Contents/Library/LoginItems/Helper.app");
    b.bundles.insert(
        APP.into(),
        Bundle {
            id: APP_ID.into(),
            path: APP.into(),
            executable: "Example".into(),
        },
    );
    b.bundles.insert(
        helper.clone(),
        Bundle {
            id: HELPER_ID.into(),
            path: helper,
            executable: "Helper".into(),
        },
    );
    b.files.insert(
        format!("{APP}/Contents/Library/LaunchAgents/{AGENT_PLIST}"),
        job_plist(AGENT_LABEL, "Contents/Resources/agent", true),
    );
    b.files.insert(
        format!("{APP}/Contents/Library/LaunchDaemons/{DAEMON_PLIST}"),
        job_plist(DAEMON_LABEL, "Contents/Resources/daemon", true),
    );
    b.main = Some(APP.into());
    b
}

/// Y01 stand-in: domains, loaded jobs and the processes it started.
#[derive(Default)]
pub struct FakeLaunchd {
    pub open_gui: Vec<u32>,
    pub jobs: Vec<JobSpec>,
    /// (domain, label, program) for each start, in order.
    pub started: Vec<(Domain, String, String)>,
    pub fail_loads: bool,
    /// Every load request, accepted or not.
    pub attempts: Vec<JobSpec>,
}

impl FakeLaunchd {
    /// A fresh launchd after boot and login of `uid` (session restart).
    pub fn session(uid: u32) -> Self {
        FakeLaunchd {
            open_gui: vec![uid],
            ..Default::default()
        }
    }
    pub fn running(&self, domain: Domain, label: &str) -> bool {
        self.started
            .iter()
            .any(|(d, l, _)| *d == domain && l == label)
            && self.loaded(domain, label)
    }
}

impl LaunchdJobs for FakeLaunchd {
    fn load(&mut self, job: &JobSpec) -> Result<(), LaunchdError> {
        self.attempts.push(job.clone());
        if let Domain::Gui(uid) = job.domain {
            if !self.open_gui.contains(&uid) {
                return Err(LaunchdError::NoDomain);
            }
        }
        if self.fail_loads {
            return Err(LaunchdError::Failed);
        }
        if self.loaded(job.domain, &job.label) {
            return Err(LaunchdError::Exists);
        }
        self.jobs.push(job.clone());
        if job.run_at_load {
            self.started
                .push((job.domain, job.label.clone(), job.program.clone()));
        }
        Ok(())
    }
    fn unload(&mut self, domain: Domain, label: &str) -> Result<(), LaunchdError> {
        let i = self
            .jobs
            .iter()
            .position(|j| j.domain == domain && j.label == label)
            .ok_or(LaunchdError::NotLoaded)?;
        self.jobs.remove(i);
        Ok(())
    }
    fn loaded(&self, domain: Domain, label: &str) -> bool {
        self.jobs
            .iter()
            .any(|j| j.domain == domain && j.label == label)
    }
}

/// Durable file system: survives a session restart because tests keep it.
#[derive(Default)]
pub struct MemFs {
    pub files: BTreeMap<String, Vec<u8>>,
    pub read_only: bool,
}

impl Fs for MemFs {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        if self.read_only {
            return Err(FsError);
        }
        self.files.insert(path.into(), bytes.to_vec());
        Ok(())
    }
}

/// Collects serial records.
#[derive(Default)]
pub struct TrapLog {
    pub lines: Vec<String>,
}

impl Trap for TrapLog {
    fn record(&mut self, line: &str) {
        self.lines.push(line.to_string());
    }
}

/// The check that catches UNSUPPORTED records: any record fails a success run.
pub fn success_run_passes(log: &TrapLog) -> Result<(), String> {
    match log.lines.iter().find(|l| l.starts_with("T0 UNSUPPORTED ")) {
        Some(l) => Err(l.clone()),
        None => Ok(()),
    }
}
