//! What the resolver needs to know about one file in the store.

use crate::version::Version;
use alloc::string::String;
use alloc::vec::Vec;

/// What a file is, as far as search-path resolution cares.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Dylib,
    Bundle,
    Executable,
    /// A thin arm64 Mach-O of another file type (object, dSYM, ...).
    OtherMachO,
    /// Mach-O for another CPU or subtype (arm64e, x86_64), or a fat file without a usable slice.
    WrongArch,
    /// Not a Mach-O file at all.
    NotMachO,
    /// A Mach-O header whose load commands do not fit or do not parse.
    Malformed,
}

impl FileKind {
    pub fn name(self) -> &'static str {
        match self {
            FileKind::Dylib => "dylib",
            FileKind::Bundle => "bundle",
            FileKind::Executable => "executable",
            FileKind::OtherMachO => "other_macho",
            FileKind::WrongArch => "wrong_arch",
            FileKind::NotMachO => "not_macho",
            FileKind::Malformed => "malformed",
        }
    }
}

/// How a dependency was declared.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DepKind {
    /// LC_LOAD_DYLIB
    Normal,
    /// LC_LOAD_WEAK_DYLIB: absence is not an error.
    Weak,
    /// LC_REEXPORT_DYLIB (umbrella frameworks)
    Reexport,
    /// LC_LOAD_UPWARD_DYLIB
    Upward,
}

impl DepKind {
    pub fn name(self) -> &'static str {
        match self {
            DepKind::Normal => "normal",
            DepKind::Weak => "weak",
            DepKind::Reexport => "reexport",
            DepKind::Upward => "upward",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Dep {
    pub path: String,
    pub kind: DepKind,
    /// The compatibility version the client was linked against (the minimum it accepts).
    pub compat: Version,
    pub current: Version,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImageInfo {
    pub kind: FileKind,
    /// LC_ID_DYLIB name, for dylibs.
    pub install_name: Option<String>,
    pub current: Version,
    pub compat: Version,
    /// LC_RPATH entries in load-command order, unexpanded.
    pub rpaths: Vec<String>,
    /// Dependencies in load-command order (ordinal order).
    pub deps: Vec<Dep>,
}

impl ImageInfo {
    pub fn of_kind(kind: FileKind) -> Self {
        ImageInfo {
            kind,
            install_name: None,
            current: Version(0),
            compat: Version(0),
            rpaths: Vec::new(),
            deps: Vec::new(),
        }
    }
}
