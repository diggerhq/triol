//! A12: pure dynamic link planner for a closed subset of thin arm64 Mach-O.
//!
//! Input: immutable image bytes from a guest image store (install path -> bytes), the
//! main executable's store path and one slide per image. Output: a `LinkPlan` (load
//! order, ordinals, exports used, initializer order, per-image slide, checked fixup
//! actions) or the first `PlanError`. Nothing is mapped, no host file system or host
//! symbol table is consulted, and no Apple cache is read.
#![no_std]

extern crate alloc;

pub mod fixups;
pub mod json;
pub mod macho;
mod plan;
pub mod read;
pub mod tlv;
pub mod trie;

pub use plan::{
    plan, plan_with_aliases, plan_with_lookup, plan_with_reexports, plan_with_upward,
    plan_with_weak, survey, Action, FixupAction, LinkPlan, PlannedDep, PlannedImage,
    PlannedSegment, Request, Store, HOST_FIXUPS, LARGE_MAX_IMAGES, MAX_IMAGES,
};
#[cfg(not(target_os = "none"))]
pub use plan::{plan_host_aliases, survey_host_aliases};
pub use tlv::{PlannedTlv, TlvDescriptor, TlvRange, TlvTemplate, TlvThunk};

use alloc::string::String;

/// Structural error in input bytes: `what` failed at byte offset `at` of the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed {
    pub what: &'static str,
    pub at: u64,
}

/// Mechanisms outside the A12 subset. Each is a typed, reportable reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsupported {
    CpuSubtype(u32),
    FileType(u32),
    HeaderFlags(u32),
    TlvVariablePointers,
    TlvInitFunctions,
    TlvAlignment(u32),
    TlvExport,
    WeakCoalescing,
    LoadCommand(u32),
    UnixThreadEntry,
    Encryption,
    Rpath,
    RelativeDylibPath,
    ReexportDylib,
    UpwardDylib,
    LazyLoadDylib,
    MixedFixupFormats,
    InitFuncOffsets,
    TermFuncs,
    RebaseType(u8),
    BindType(u8),
    ThreadedBind,
    FlatLookup,
    WeakLookup,
    ExportReexport,
    ExportResolver,
    ExportFlags(u64),
    ChainedVersion(u32),
    ChainedImportFormat(u32),
    ChainedSymbolsFormat(u32),
    ChainedPointerFormat(u16),
    ChainedMultiStart,
    ChainedHigh8,
    DependencyCycle,
    NonPieSlide,
}

impl Unsupported {
    pub fn name(&self) -> &'static str {
        use Unsupported::*;
        match self {
            CpuSubtype(_) => "cpu_subtype",
            FileType(_) => "file_type",
            HeaderFlags(_) => "header_flags",
            TlvVariablePointers => "tlv_variable_pointers",
            TlvInitFunctions => "tlv_init_functions",
            TlvAlignment(_) => "tlv_alignment",
            TlvExport => "tlv_export",
            WeakCoalescing => "weak_definition_coalescing",
            LoadCommand(_) => "load_command",
            UnixThreadEntry => "lc_unixthread_in_dynamic_profile",
            Encryption => "encryption_info",
            Rpath => "lc_rpath",
            RelativeDylibPath => "relative_dylib_path",
            ReexportDylib => "reexport_dylib",
            UpwardDylib => "upward_dylib",
            LazyLoadDylib => "lazy_load_dylib",
            MixedFixupFormats => "mixed_fixup_formats",
            InitFuncOffsets => "init_func_offsets",
            TermFuncs => "mod_term_funcs",
            RebaseType(_) => "rebase_type",
            BindType(_) => "bind_type",
            ThreadedBind => "threaded_bind",
            FlatLookup => "flat_lookup_ordinal",
            WeakLookup => "weak_lookup_ordinal",
            ExportReexport => "export_reexport",
            ExportResolver => "export_stub_resolver",
            ExportFlags(_) => "export_flags",
            ChainedVersion(_) => "chained_fixups_version",
            ChainedImportFormat(_) => "chained_import_format",
            ChainedSymbolsFormat(_) => "chained_symbols_format",
            ChainedPointerFormat(_) => "chained_pointer_format",
            ChainedMultiStart => "chained_multi_start",
            ChainedHigh8 => "chained_high8",
            DependencyCycle => "dependency_cycle",
            NonPieSlide => "non_pie_slide",
        }
    }

    /// Numeric detail, when the mechanism carries one.
    pub fn value(&self) -> Option<u64> {
        use Unsupported::*;
        match *self {
            CpuSubtype(v)
            | FileType(v)
            | HeaderFlags(v)
            | LoadCommand(v)
            | ChainedVersion(v)
            | ChainedImportFormat(v)
            | ChainedSymbolsFormat(v)
            | TlvAlignment(v) => Some(v as u64),
            RebaseType(v) | BindType(v) => Some(v as u64),
            ChainedPointerFormat(v) => Some(v as u64),
            ExportFlags(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Malformed(Malformed),
    Unsupported(Unsupported),
    MissingDylib,
    NotADylib,
    NotAnExecutable,
    IdMismatch,
    TooManyImages,
    UnresolvedSymbol,
    BadOrdinal(i64),
    FixupBounds {
        segment: u64,
        offset: u64,
        why: &'static str,
    },
    TooManyFixups,
    DuplicateFixup {
        addr: u64,
    },
    RebaseTarget {
        addr: u64,
    },
    Slide {
        why: &'static str,
    },
    ImageOverlap,
    Initializer {
        addr: u64,
        why: &'static str,
    },
    Entry {
        why: &'static str,
    },
    /// Thread-local variable sections that cannot be registered as they are (A12-1).
    Tlv {
        why: &'static str,
    },
}

/// The first reason a plan cannot be produced. `image` is the store path of the image
/// whose bytes or dependency caused it; `detail` names the dependency, symbol or cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanError {
    pub image: String,
    pub kind: ErrorKind,
    pub detail: String,
}

impl PlanError {
    /// `unsupported` for a mechanism outside the subset, `fail` for invalid input.
    pub fn status(&self) -> &'static str {
        match self.kind {
            ErrorKind::Unsupported(_) => "unsupported",
            _ => "fail",
        }
    }

    pub fn reason(&self) -> &'static str {
        match &self.kind {
            ErrorKind::Malformed(_) => "malformed",
            ErrorKind::Unsupported(u) => u.name(),
            ErrorKind::MissingDylib => "missing_dylib",
            ErrorKind::NotADylib => "not_a_dylib",
            ErrorKind::NotAnExecutable => "not_an_executable",
            ErrorKind::IdMismatch => "install_name_mismatch",
            ErrorKind::TooManyImages => "too_many_images",
            ErrorKind::UnresolvedSymbol => "unresolved_symbol",
            ErrorKind::BadOrdinal(_) => "bad_ordinal",
            ErrorKind::FixupBounds { .. } => "fixup_bounds",
            ErrorKind::TooManyFixups => "too_many_fixups",
            ErrorKind::DuplicateFixup { .. } => "duplicate_fixup",
            ErrorKind::RebaseTarget { .. } => "rebase_target_outside_image",
            ErrorKind::Slide { .. } => "bad_slide",
            ErrorKind::ImageOverlap => "image_overlap",
            ErrorKind::Initializer { .. } => "bad_initializer",
            ErrorKind::Entry { .. } => "bad_entry",
            ErrorKind::Tlv { .. } => "bad_tlv",
        }
    }
}
