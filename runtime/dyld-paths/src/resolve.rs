//! The resolver: candidate generation in dyld's order, dependency-closure order, dlopen, and
//! compatibility-version checks.
//!
//! Search order for one load path `P` requested by image `R` (documented dyld behaviour, see
//! README "Sources"):
//!
//! 1. An already loaded image whose install name is exactly `P` is reused.
//! 2. If `P` is a framework path: each `DYLD_FRAMEWORK_PATH` dir + the framework partial path.
//! 3. Each `DYLD_LIBRARY_PATH` dir + the leaf name of `P`.
//! 4. `P` itself: `@executable_path/` is the main executable's directory, `@loader_path/` is
//!    `R`'s directory, `@rpath/` expands through every LC_RPATH of `R`, then of the image that
//!    loaded `R`, and so on to the main executable (for dlopen: the caller, then the main
//!    executable). `@loader_path` inside an LC_RPATH is the directory of the image carrying it.
//!    A relative path is taken against the current directory if the profile allows it.
//! 5. Fallbacks: for a framework path each `DYLD_FALLBACK_FRAMEWORK_PATH` dir + partial path,
//!    then (for every path) each `DYLD_FALLBACK_LIBRARY_PATH` dir + leaf name. The profile's
//!    defaults stand in when the variable is unset.
//!
//! With `DYLD_IMAGE_SUFFIX` each candidate is tried with the suffix first, then plain. A
//! candidate whose real path matches a loaded image reuses it. Candidates that exist but are
//! not loadable (wrong arch, not Mach-O, wrong file type) are recorded and skipped.
//!
//! Closure order: after an image is added, all its direct dependencies are resolved in
//! load-command order, then each dependency's own dependencies, depth first.

use crate::image::{DepKind, FileKind, ImageInfo};
use crate::path::{dirname, framework_partial_path, join, leaf, with_suffix};
use crate::store::{realpath, Miss, Store};
use crate::version::Version;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// The variables a profile may honour. Others (and all of these, when not allowed) are ignored
/// and listed in `Settings::ignored`.
pub const KNOWN_VARS: [&str; 7] = [
    "DYLD_FRAMEWORK_PATH",
    "DYLD_LIBRARY_PATH",
    "DYLD_FALLBACK_FRAMEWORK_PATH",
    "DYLD_FALLBACK_LIBRARY_PATH",
    "DYLD_IMAGE_SUFFIX",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
];

/// Fixed maximum of images in one process (contract: fixed maxima, overflow reported).
pub const MAX_IMAGES: usize = 2048;
/// Fixed maximum of search candidates for one load path.
pub const MAX_CANDIDATES: usize = 4096;

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    /// Which DYLD_* / LD_* variables are honoured.
    pub allowed_env: Vec<String>,
    /// Relative load paths and relative LC_RPATHs are resolved against `cwd` when true; otherwise
    /// they are recorded as rejected (dyld's behaviour for restricted processes).
    pub allow_relative: bool,
    pub cwd: Option<String>,
    pub default_fallback_framework: Vec<String>,
    pub default_fallback_library: Vec<String>,
    pub max_images: usize,
}

impl Profile {
    /// An unrestricted macOS command-line process: every search variable honoured; the dyld
    /// fallback defaults of current macOS.
    pub fn macos_cli() -> Self {
        Profile {
            name: "macos_cli".to_string(),
            allowed_env: KNOWN_VARS[..6].iter().map(|s| s.to_string()).collect(),
            allow_relative: true,
            cwd: None,
            default_fallback_framework: vec![
                "/Library/Frameworks".to_string(),
                "/System/Library/Frameworks".to_string(),
            ],
            default_fallback_library: vec!["/usr/local/lib".to_string(), "/usr/lib".to_string()],
            max_images: MAX_IMAGES,
        }
    }

    /// A restricted process (hardened runtime, setuid, SIP-protected): no DYLD_* variables, no
    /// relative paths; default fallbacks still apply.
    pub fn restricted() -> Self {
        Profile {
            name: "restricted".to_string(),
            allowed_env: Vec::new(),
            allow_relative: false,
            ..Profile::macos_cli()
        }
    }
}

/// The search settings after applying the profile to the environment.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub framework_path: Vec<String>,
    pub library_path: Vec<String>,
    pub fallback_framework: Vec<String>,
    pub fallback_library: Vec<String>,
    pub ld_library_path: Vec<String>,
    pub image_suffix: Option<String>,
    /// Names of environment variables that look like loader settings but were not honoured.
    pub ignored: Vec<String>,
}

fn split_list(v: &str) -> Vec<String> {
    v.split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

impl Settings {
    pub fn new(profile: &Profile, env: &[(String, String)]) -> Self {
        let mut s = Settings {
            fallback_framework: profile.default_fallback_framework.clone(),
            fallback_library: profile.default_fallback_library.clone(),
            ..Settings::default()
        };
        for (k, v) in env {
            let looks = k.starts_with("DYLD_") || k == "LD_LIBRARY_PATH";
            if !looks {
                continue;
            }
            if !profile.allowed_env.iter().any(|a| a == k) {
                s.ignored.push(k.clone());
                continue;
            }
            match k.as_str() {
                "DYLD_FRAMEWORK_PATH" => s.framework_path = split_list(v),
                "DYLD_LIBRARY_PATH" => s.library_path = split_list(v),
                "DYLD_FALLBACK_FRAMEWORK_PATH" => s.fallback_framework = split_list(v),
                "DYLD_FALLBACK_LIBRARY_PATH" => s.fallback_library = split_list(v),
                "DYLD_IMAGE_SUFFIX" => s.image_suffix = Some(v.clone()).filter(|v| !v.is_empty()),
                "LD_LIBRARY_PATH" => s.ld_library_path = split_list(v),
                _ => s.ignored.push(k.clone()),
            }
        }
        s
    }
}

/// Where a candidate path came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Main,
    InstallName,
    FrameworkPathEnv,
    LibraryPathEnv,
    LdLibraryPathEnv,
    ExecutablePath,
    LoaderPath,
    /// LC_RPATH number `index` of loaded image `image`.
    Rpath {
        image: usize,
        index: usize,
    },
    AsIs,
    Cwd,
    FallbackFramework,
    FallbackLibrary,
}

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Origin::Main => "main",
            Origin::InstallName => "install_name",
            Origin::FrameworkPathEnv => "DYLD_FRAMEWORK_PATH",
            Origin::LibraryPathEnv => "DYLD_LIBRARY_PATH",
            Origin::LdLibraryPathEnv => "LD_LIBRARY_PATH",
            Origin::ExecutablePath => "executable_path",
            Origin::LoaderPath => "loader_path",
            Origin::Rpath { .. } => "rpath",
            Origin::AsIs => "as_is",
            Origin::Cwd => "cwd",
            Origin::FallbackFramework => "DYLD_FALLBACK_FRAMEWORK_PATH",
            Origin::FallbackLibrary => "DYLD_FALLBACK_LIBRARY_PATH",
        }
    }
}

/// Why a candidate was not used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    NoSuchFile,
    SymlinkLoop,
    PathTooLong,
    NotMachO,
    Malformed,
    WrongArch,
    /// A Mach-O of the wrong file type for this load (e.g. an executable as a dependency).
    WrongType,
    RelativeNotAllowed,
}

impl Reason {
    pub fn name(self) -> &'static str {
        match self {
            Reason::NoSuchFile => "no_such_file",
            Reason::SymlinkLoop => "symlink_loop",
            Reason::PathTooLong => "path_too_long",
            Reason::NotMachO => "not_macho",
            Reason::Malformed => "malformed",
            Reason::WrongArch => "wrong_arch",
            Reason::WrongType => "wrong_type",
            Reason::RelativeNotAllowed => "relative_not_allowed",
        }
    }

    /// dyld's wording in a tried list.
    pub fn text(self) -> &'static str {
        match self {
            Reason::NoSuchFile => "no such file",
            Reason::SymlinkLoop => "too many levels of symbolic links",
            Reason::PathTooLong => "file name too long",
            Reason::NotMachO => "not a mach-o file",
            Reason::Malformed => "mach-o file, but is malformed",
            Reason::WrongArch => "mach-o file, but is an incompatible architecture",
            Reason::WrongType => "mach-o file, but is an incompatible type",
            Reason::RelativeNotAllowed => "relative path not allowed in restricted program",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tried {
    pub path: String,
    pub reason: Reason,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Error {
    /// dyld "Library not loaded" (dependency) or dlopen failure: nothing loadable was found.
    LibraryNotLoaded {
        path: String,
        referenced_from: String,
        dlopen: bool,
        /// `@rpath/` load path and no LC_RPATH in the chain ("no LC_RPATH's found").
        no_rpaths: bool,
        tried: Vec<Tried>,
    },
    /// dyld "Incompatible library version".
    IncompatibleVersion {
        client: String,
        required: Version,
        library: String,
        provided: Version,
    },
    /// The main executable itself could not be used.
    BadMain {
        path: String,
        reason: Reason,
    },
    TooManyImages {
        max: usize,
    },
    TooManyCandidates {
        path: String,
    },
    BadCaller {
        caller: usize,
    },
}

impl Error {
    pub fn class(&self) -> &'static str {
        match self {
            Error::LibraryNotLoaded { .. } => "library_not_loaded",
            Error::IncompatibleVersion { .. } => "incompatible_library_version",
            Error::BadMain { .. } => "bad_main",
            Error::TooManyImages { .. } => "too_many_images",
            Error::TooManyCandidates { .. } => "too_many_candidates",
            Error::BadCaller { .. } => "bad_caller",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LibraryNotLoaded {
                path,
                referenced_from,
                dlopen,
                no_rpaths,
                tried,
            } => {
                if *dlopen {
                    write!(f, "dlopen({path}, 0x0001): ")?;
                } else {
                    write!(
                        f,
                        "Library not loaded: {path}\n  Referenced from: {referenced_from}\n  Reason: "
                    )?;
                }
                if *no_rpaths && tried.is_empty() {
                    return write!(f, "no LC_RPATH's found");
                }
                write!(f, "tried: ")?;
                for (i, t) in tried.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "'{}' ({})", t.path, t.reason.text())?;
                }
                if *no_rpaths {
                    write!(f, ", no LC_RPATH's found")?;
                }
                Ok(())
            }
            Error::IncompatibleVersion {
                client,
                required,
                library,
                provided,
            } => write!(
                f,
                "Incompatible library version: {client} requires version {required} or later, but {library} provides version {provided}"
            ),
            Error::BadMain { path, reason } => write!(f, "cannot load main executable '{path}' ({})", reason.text()),
            Error::TooManyImages { max } => write!(f, "too many images (max {max})"),
            Error::TooManyCandidates { path } => write!(f, "too many search candidates for {path}"),
            Error::BadCaller { caller } => write!(f, "dlopen caller {caller} is not a loaded image"),
        }
    }
}

/// One image in load order.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The candidate path that found it (absolute, before symlink resolution).
    pub path: String,
    /// The canonical path; identity for deduplication.
    pub real: String,
    pub info: ImageInfo,
    pub origin: Origin,
    /// The image whose load command or dlopen call brought it in (None for the main executable).
    pub loaded_by: Option<usize>,
    /// Images whose LC_RPATHs serve this image's `@rpath/` loads: itself first.
    pub chain: Vec<usize>,
    deps_done: bool,
}

/// One resolved dependency edge: `deps[dep]` of image `from` is image `to` (None: absent weak).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    pub from: usize,
    pub dep: usize,
    pub to: Option<usize>,
}

pub struct Session<'s, S: Store + ?Sized> {
    store: &'s S,
    pub profile: Profile,
    pub settings: Settings,
    pub images: Vec<Loaded>,
    pub links: Vec<Link>,
}

struct Cand {
    path: String,
    origin: Origin,
    reject: Option<Reason>,
}

enum Req<'a> {
    /// A load command `deps[dep]` of image `from`.
    Dep {
        from: usize,
        dep: usize,
        path: &'a str,
    },
    /// dlopen(path) from image `caller`.
    Dlopen { caller: usize, path: &'a str },
}

/// Starts a process: resolves the main executable and its whole dependency closure.
pub fn launch<'s, S: Store + ?Sized>(
    store: &'s S,
    profile: Profile,
    env: &[(String, String)],
    main: &str,
) -> Result<Session<'s, S>, Error> {
    let settings = Settings::new(&profile, env);
    let (real, info) = realpath(store, main).map_err(|m| Error::BadMain {
        path: main.to_string(),
        reason: miss_reason(m),
    })?;
    match info.kind {
        FileKind::Executable => {}
        k => {
            return Err(Error::BadMain {
                path: main.to_string(),
                reason: kind_reason(k).unwrap_or(Reason::WrongType),
            })
        }
    }
    let mut s = Session {
        store,
        profile,
        settings,
        images: Vec::new(),
        links: Vec::new(),
    };
    s.images.push(Loaded {
        path: main.to_string(),
        real,
        info: info.clone(),
        origin: Origin::Main,
        loaded_by: None,
        chain: vec![0],
        deps_done: false,
    });
    s.load_dependents(0)?;
    Ok(s)
}

fn miss_reason(m: Miss) -> Reason {
    match m {
        Miss::NoSuchFile => Reason::NoSuchFile,
        Miss::SymlinkLoop => Reason::SymlinkLoop,
        Miss::PathTooLong => Reason::PathTooLong,
    }
}

fn kind_reason(k: FileKind) -> Option<Reason> {
    match k {
        FileKind::NotMachO => Some(Reason::NotMachO),
        FileKind::Malformed => Some(Reason::Malformed),
        FileKind::WrongArch => Some(Reason::WrongArch),
        _ => None,
    }
}

impl<'s, S: Store + ?Sized> Session<'s, S> {
    /// The main executable's real path (what `@executable_path` is relative to).
    pub fn main_real(&self) -> &str {
        &self.images[0].real
    }

    /// dlopen(path) from loaded image `caller`. Returns the image index. On failure every image
    /// added by this call is removed again, as dyld does.
    pub fn dlopen(&mut self, caller: usize, path: &str) -> Result<usize, Error> {
        if caller >= self.images.len() {
            return Err(Error::BadCaller { caller });
        }
        let (ni, nl) = (self.images.len(), self.links.len());
        let r = self.resolve(Req::Dlopen { caller, path }).and_then(|idx| {
            let idx = idx.ok_or(Error::BadCaller { caller })?;
            self.load_dependents(idx)?;
            Ok(idx)
        });
        if r.is_err() {
            // Images before `ni` finished their dependents earlier, so only new ones go.
            self.images.truncate(ni);
            self.links.truncate(nl);
        }
        r
    }

    fn load_dependents(&mut self, idx: usize) -> Result<(), Error> {
        if self.images[idx].deps_done {
            return Ok(());
        }
        self.images[idx].deps_done = true;
        let n = self.images[idx].info.deps.len();
        let mut direct = Vec::with_capacity(n);
        for dep in 0..n {
            let path = self.images[idx].info.deps[dep].path.clone();
            let to = self.resolve(Req::Dep {
                from: idx,
                dep,
                path: &path,
            })?;
            self.links.push(Link { from: idx, dep, to });
            if let Some(t) = to {
                direct.push(t);
            }
        }
        for t in direct {
            self.load_dependents(t)?;
        }
        Ok(())
    }

    fn resolve(&mut self, req: Req<'_>) -> Result<Option<usize>, Error> {
        let (requester, path, is_dlopen) = match req {
            Req::Dep { from, path, .. } => (from, path, false),
            Req::Dlopen { caller, path } => (caller, path, true),
        };
        let (weak, required) = match req {
            Req::Dep { from, dep, .. } => {
                let d = &self.images[from].info.deps[dep];
                (d.kind == DepKind::Weak, Some(d.compat))
            }
            Req::Dlopen { .. } => (false, None),
        };

        // 1. Already loaded under this install name.
        let mut found: Option<usize> = self
            .images
            .iter()
            .position(|im| im.info.install_name.as_deref() == Some(path));

        let mut tried = Vec::new();
        let mut no_rpaths = false;
        if found.is_none() {
            let (cands, nr) = self.candidates(requester, path, is_dlopen)?;
            no_rpaths = nr;
            for c in cands {
                if let Some(r) = c.reject {
                    tried.push(Tried {
                        path: c.path,
                        reason: r,
                    });
                    continue;
                }
                match self.try_candidate(&c, requester, is_dlopen)? {
                    Ok(idx) => {
                        found = Some(idx);
                        break;
                    }
                    Err(r) => tried.push(Tried {
                        path: c.path,
                        reason: r,
                    }),
                }
            }
        }

        let Some(idx) = found else {
            if weak {
                return Ok(None);
            }
            return Err(Error::LibraryNotLoaded {
                path: path.to_string(),
                referenced_from: self.images[requester].real.clone(),
                dlopen: is_dlopen,
                no_rpaths,
                tried,
            });
        };

        // Install-name compatibility-version check (load commands only; dlopen has none).
        if let Some(required) = required {
            let provided = self.images[idx].info.compat;
            // COMPAT-CHECK (check.sh's mutant removes this condition)
            if provided < required {
                return Err(Error::IncompatibleVersion {
                    client: self.images[requester].real.clone(),
                    required,
                    library: self.images[idx].real.clone(),
                    provided,
                });
            }
        }
        Ok(Some(idx))
    }

    /// Checks one candidate: Ok(Ok(index)) of a reused or newly added image, Ok(Err(reason)) to
    /// record it as tried and go on, Err on a hard limit.
    fn try_candidate(
        &mut self,
        c: &Cand,
        requester: usize,
        is_dlopen: bool,
    ) -> Result<Result<usize, Reason>, Error> {
        let (real, info) = match realpath(self.store, &c.path) {
            Ok(x) => x,
            Err(m) => return Ok(Err(miss_reason(m))),
        };
        if let Some(i) = self.images.iter().position(|im| im.real == real) {
            return Ok(Ok(i));
        }
        if let Some(r) = kind_reason(info.kind) {
            return Ok(Err(r));
        }
        let ok = match info.kind {
            FileKind::Dylib => true,
            FileKind::Bundle => is_dlopen,
            _ => false,
        };
        if !ok {
            return Ok(Err(Reason::WrongType));
        }
        let max = self.profile.max_images.min(MAX_IMAGES);
        if self.images.len() >= max {
            return Err(Error::TooManyImages { max });
        }
        let idx = self.images.len();
        let mut chain = vec![idx];
        if is_dlopen {
            chain.push(requester);
            if requester != 0 {
                chain.push(0);
            }
        } else {
            chain.extend_from_slice(&self.images[requester].chain);
        }
        self.images.push(Loaded {
            path: c.path.clone(),
            real,
            info: info.clone(),
            origin: c.origin,
            loaded_by: Some(requester),
            chain,
            deps_done: false,
        });
        Ok(Ok(idx))
    }

    fn candidates(
        &self,
        requester: usize,
        path: &str,
        is_dlopen: bool,
    ) -> Result<(Vec<Cand>, bool), Error> {
        let st = &self.settings;
        let mut out: Vec<Cand> = Vec::new();
        let mut no_rpaths = false;
        let lf = leaf(path);
        let fw = framework_partial_path(path);
        let bare_leaf = is_dlopen && !path.contains('/');

        let push = |out: &mut Vec<Cand>, p: String, origin: Origin| -> Result<(), Error> {
            if out.len() + 2 > MAX_CANDIDATES {
                return Err(Error::TooManyCandidates {
                    path: path.to_string(),
                });
            }
            let (p, reject) = self.absolutise(p);
            if let Some(sfx) = &st.image_suffix {
                if reject.is_none() {
                    out.push(Cand {
                        path: with_suffix(&p, sfx),
                        origin,
                        reject: None,
                    });
                }
            }
            out.push(Cand {
                path: p,
                origin,
                reject,
            });
            Ok(())
        };

        if let Some(fp) = fw {
            for d in &st.framework_path {
                push(&mut out, join(d, fp), Origin::FrameworkPathEnv)?;
            }
        }
        if bare_leaf {
            for d in &st.ld_library_path {
                push(&mut out, join(d, lf), Origin::LdLibraryPathEnv)?;
            }
        }
        for d in &st.library_path {
            push(&mut out, join(d, lf), Origin::LibraryPathEnv)?;
        }

        if let Some(rest) = path.strip_prefix("@executable_path/") {
            push(
                &mut out,
                join(dirname(self.main_real()), rest),
                Origin::ExecutablePath,
            )?;
        } else if let Some(rest) = path.strip_prefix("@loader_path/") {
            let dir = dirname(&self.images[requester].real).to_string();
            push(&mut out, join(&dir, rest), Origin::LoaderPath)?;
        } else if let Some(rest) = path.strip_prefix("@rpath/") {
            let chain: Vec<usize> = if is_dlopen {
                let mut c = vec![requester];
                if requester != 0 {
                    c.push(0);
                }
                c
            } else {
                self.images[requester].chain.clone()
            };
            let mut any = false;
            for &im in &chain {
                for (index, r) in self.images[im].info.rpaths.iter().enumerate() {
                    any = true;
                    let base = self.expand_rpath(im, r);
                    push(
                        &mut out,
                        join(&base, rest),
                        Origin::Rpath { image: im, index },
                    )?;
                }
            }
            no_rpaths = !any;
        } else if path.starts_with('@') {
            // Unknown @ token: dyld takes it literally, which cannot exist.
            out.push(Cand {
                path: path.to_string(),
                origin: Origin::AsIs,
                reject: Some(Reason::NoSuchFile),
            });
        } else if bare_leaf {
            if let Some(cwd) = &self.profile.cwd {
                if self.profile.allow_relative {
                    push(&mut out, join(cwd, lf), Origin::Cwd)?;
                }
            }
        } else {
            push(&mut out, path.to_string(), Origin::AsIs)?;
        }

        if let Some(fp) = fw {
            for d in &st.fallback_framework {
                push(&mut out, join(d, fp), Origin::FallbackFramework)?;
            }
        }
        for d in &st.fallback_library {
            push(&mut out, join(d, lf), Origin::FallbackLibrary)?;
        }
        Ok((out, no_rpaths))
    }

    /// Expands the tokens an LC_RPATH may start with, relative to the image that carries it.
    fn expand_rpath(&self, image: usize, r: &str) -> String {
        if let Some(rest) = r.strip_prefix("@loader_path") {
            if rest.is_empty() || rest.starts_with('/') {
                return format!("{}{}", dirname(&self.images[image].real), rest);
            }
        }
        if let Some(rest) = r.strip_prefix("@executable_path") {
            if rest.is_empty() || rest.starts_with('/') {
                return format!("{}{}", dirname(self.main_real()), rest);
            }
        }
        r.to_string()
    }

    /// Makes a candidate absolute against the profile's cwd, or rejects it.
    fn absolutise(&self, p: String) -> (String, Option<Reason>) {
        if p.starts_with('/') || p.starts_with('@') {
            return (p, None);
        }
        match (&self.profile.cwd, self.profile.allow_relative) {
            (Some(cwd), true) => (join(cwd, &p), None),
            _ => (p, Some(Reason::RelativeNotAllowed)),
        }
    }
}
