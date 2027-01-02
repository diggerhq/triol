//! Interfaces to the prerequisites. Until Y01 and Y04 land, tests supply stand-ins
//! (tests/stubs). Each trait is the smallest surface ServiceManagement needs.

use alloc::string::String;
use alloc::vec::Vec;

/// Projection of a Y04 application bundle (`Bundle` in system/launchservices/ls.h).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    /// CFBundleIdentifier.
    pub id: String,
    /// Absolute guest path of the `.app` directory, no trailing slash.
    pub path: String,
    /// CFBundleExecutable (a file name in Contents/MacOS).
    pub executable: String,
}

impl Bundle {
    /// Absolute path of the main executable.
    pub fn executable_path(&self) -> String {
        alloc::format!("{}/Contents/MacOS/{}", self.path, self.executable)
    }
}

/// Bundle lookup (Y04) and read access to bundle contents.
pub trait Bundles {
    /// The calling application's main bundle, or `None` for a process outside a bundle.
    fn main_bundle(&self) -> Option<Bundle>;
    /// The validated bundle at an absolute `.app` path.
    fn bundle_at(&self, path: &str) -> Option<Bundle>;
    /// Names of the entries of a directory inside a bundle (no recursion).
    fn list(&self, dir: &str) -> Vec<String>;
    /// Bytes of a file inside a bundle.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

/// launchd domain a job is loaded into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// `gui/<uid>`: login items and LaunchAgents of an Aqua session.
    Gui(u32),
    /// `system`: LaunchDaemons.
    System,
}

/// A job ServiceManagement asks launchd to load (Y01 `Job`, reduced).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobSpec {
    pub domain: Domain,
    pub label: String,
    /// Absolute program path (argv\[0\] when `arguments` is empty).
    pub program: String,
    pub arguments: Vec<String>,
    /// Start as soon as the job is loaded.
    pub run_at_load: bool,
}

/// Error from the launchd interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchdError {
    /// The label is already loaded in the domain.
    Exists,
    /// No such label in the domain.
    NotLoaded,
    /// The domain is not open (e.g. no session for the uid).
    NoDomain,
    /// Anything else (spawn failure, resource limit).
    Failed,
}

/// Job control in launchd (Y01 `Launchd::load`/`unload`/`find_job`).
pub trait LaunchdJobs {
    /// Load a job; launchd starts it now when `run_at_load` is set.
    fn load(&mut self, job: &JobSpec) -> Result<(), LaunchdError>;
    /// Unload (boot out) a job, stopping it if it runs.
    fn unload(&mut self, domain: Domain, label: &str) -> Result<(), LaunchdError>;
    /// Whether the label is loaded in the domain.
    fn loaded(&self, domain: Domain, label: &str) -> bool;
}

/// The file could not be written; the previous contents remain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FsError;

/// Durable guest file system for the registration store.
pub trait Fs {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Replace the file atomically (all or nothing).
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), FsError>;
}

/// Trusted-runtime trap sink. Receives the complete serial record line without LF,
/// e.g. `T0 UNSUPPORTED 1 sm_smjobbless`.
pub trait Trap {
    fn record(&mut self, line: &str);
}
