//! C03: guest user-mode Mach-O loader subset.
//!
//! Input: an A12 [`LinkPlan`], the same immutable image store it was planned from, and an
//! A06 [`AddressSpace`]. The loader re-checks every part of the plan it acts on (it treats
//! the plan as data, not as authority), maps each image's segments into fresh zeroed
//! frames with their initial protection, copies file bytes in, applies every fixup, and
//! then runs initializers exactly once, dependencies first, through a caller-supplied
//! [`Cpu`]. It never consults a host file, host symbol or Apple cache, and it has no ELF
//! code path: this crate only understands the Mach-O plan.
//!
//! Only the load commands and fixup forms measured on the C03 and A12 fixtures are
//! accepted. Everything else is an explicit [`LoadError`], never an approximation.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
mod enforce;
pub use enforce::Report;
mod lifecycle;
pub use lifecycle::{Identity, Pending, TaskSlot};
pub use tirol_codesign::{CsopsError, PageVerdict};

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tirol_link_plan::{macho, trie, Action, LinkPlan, PlanError, Request, Store};
use tirol_memory::{AddressSpace, FrameSource, HwSink, Perm, PhysMem};

/// Metadata permitted in both profiles. Payloads confer no trust.
pub const MEASURED_IGNORED: &[u32] = &[
    macho::LC_SYMTAB,
    macho::LC_DYSYMTAB,
    macho::LC_BUILD_VERSION,
    macho::LC_UUID,
    macho::LC_SOURCE_VERSION,
    macho::LC_FUNCTION_STARTS,
    macho::LC_DATA_IN_CODE,
];
/// Integrity only. The caller separately checks interpreter role and shape.
/// Never publish the interpreter's signing state as that of the main.
pub fn check_interpreter_integrity(bytes: &[u8], path: &str) -> Result<(), LoadError> {
    use tirol_codesign::{
        flags::{CS_ADHOC, CS_LINKER_SIGNED},
        sha::HashType,
    };
    let mut report = Report::default();
    let checked = enforce::Verified::check(bytes, path, &mut report, false)?;
    let bad = || LoadError::Image {
        image: path.to_string(),
        why: "unsupported interpreter signature",
    };
    let sig = checked.process.signature().ok_or_else(bad)?;
    if sig.cd.flags != (CS_ADHOC | CS_LINKER_SIGNED)
        || sig.cd.hash_type != HashType::Sha256
        || sig.cd.n_special_slots != 0
        || sig.cds.iter().flatten().count() != 1
        || sig.cms.is_some()
        || sig.range.offset as usize + sig.range.size as usize != bytes.len()
    {
        return Err(bad());
    }
    Ok(())
}

/// Share the planner's image count and default per-image fixup budget.
pub use tirol_codesign::flags::{CS_SIGNED, CS_VALID};
pub use tirol_link_plan::{LARGE_MAX_IMAGES, MAX_IMAGES};
pub const MAX_FIXUPS: usize = tirol_link_plan::fixups::MAX_FIXUPS;
/// Aggregate limit for signature-enforced aliases loads. A12 still bounds
/// each image independently and the loader re-plans before mapping.
pub const VERIFIED_ALIAS_FIXUPS: usize = 3 * MAX_FIXUPS;
/// Aggregate only. A12 independently caps decoded actions per image.
pub const LARGE_VERIFIED_ALIAS_FIXUPS: usize = 74 * 4096;
const PTR: u64 = 8;
/// Exclusive end of user virtual addresses in this profile (48-bit VA, lower half).
pub const USER_VA_END: u64 = 1 << 47;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// The planner refused the images.
    Plan(PlanError),
    /// A load command the planner ignored but the loader has not measured.
    UnsupportedCommand {
        image: String,
        cmd: u32,
    },
    /// A segment shape outside the subset (alignment, protection, reserved with bytes).
    UnsupportedSegment {
        image: String,
        segment: String,
        why: &'static str,
    },
    /// The plan does not match the bytes handed to the loader.
    Image {
        image: String,
        why: &'static str,
    },
    /// Two images, or an image and the reserved zero page, share addresses.
    Overlap {
        image: String,
        other: String,
    },
    /// A fixup would write or point outside the mapped objects it belongs to.
    FixupEscape {
        addr: u64,
        why: &'static str,
    },
    /// An A06 operation failed.
    Memory {
        image: String,
        op: &'static str,
        err: tirol_memory::Error,
    },
    TooMany {
        what: &'static str,
    },
    /// Initializers already ran (or started and failed); they never run twice.
    AlreadyInitialized,
    /// Code was called before initialization finished.
    NotInitialized,
    /// An initializer faulted; the program stays unusable.
    InitFault {
        image: usize,
        pc: u64,
        fault: Fault,
    },
    /// A called function faulted.
    CallFault {
        pc: u64,
        fault: Fault,
    },
    /// `lookup` found no such export in a loaded image.
    NoSuchSymbol {
        image: String,
        symbol: String,
    },
}

impl LoadError {
    /// `unsupported` for a mechanism outside the subset, `fail` otherwise.
    pub fn status(&self) -> &'static str {
        match self {
            LoadError::Plan(p) => p.status(),
            LoadError::UnsupportedCommand { .. } | LoadError::UnsupportedSegment { .. } => {
                "unsupported"
            }
            _ => "fail",
        }
    }

    pub fn reason(&self) -> &'static str {
        match self {
            LoadError::Plan(p) => p.reason(),
            LoadError::UnsupportedCommand { .. } => "unsupported_command",
            LoadError::UnsupportedSegment { .. } => "unsupported_segment",
            LoadError::Image { .. } => "image_mismatch",
            LoadError::Overlap { .. } => "overlap",
            LoadError::FixupEscape { .. } => "fixup_escape",
            LoadError::Memory { .. } => "memory",
            LoadError::TooMany { .. } => "too_many",
            LoadError::AlreadyInitialized => "already_initialized",
            LoadError::NotInitialized => "not_initialized",
            LoadError::InitFault { .. } => "init_fault",
            LoadError::CallFault { .. } => "call_fault",
            LoadError::NoSuchSymbol { .. } => "no_such_symbol",
        }
    }
}

/// Why guest code stopped abnormally, as reported by a [`Cpu`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub pc: u64,
    pub why: &'static str,
}

/// Something that runs user code in the loaded address space: the real EL0 path in the
/// kernel later, a test double now. `call` runs from `pc` with `args` in x0.. and
/// returns x0 when the callee returns to the caller.
pub trait Cpu {
    fn call(&mut self, pc: u64, args: &[u64]) -> Result<u64, Fault>;
}

/// One mapped segment of a loaded image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapped {
    pub name: String,
    pub va: u64,
    /// Declared extent, excluding any zero padding in the final page.
    pub len: u64,
    pub perm: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlvV0 {
    /// Slid start of a contiguous array of 24-byte descriptors.
    pub descriptors: u64,
    pub count: u64,
    pub template: tirol_link_plan::TlvTemplate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedImage {
    pub path: String,
    pub slide: u64,
    pub base: u64,
    /// Mapped segments. A prot-0 reserve (`__PAGEZERO`) is listed in `reserved` instead.
    pub mapped: Vec<Mapped>,
    /// Half-open file range only. Only present after enforced main verification.
    pub signature: Option<core::ops::Range<u64>>,
    /// Registration input for C05, available before initializers. No thread storage.
    pub tlv_v0: Option<TlvV0>,
    pub reserved: Vec<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InitState {
    Pending,
    /// Started; stays here if an initializer faults, so nothing reruns.
    Started,
    Done,
}

/// A loaded program. Holds no reference to the address space; callers pass it a [`Cpu`]
/// bound to the same space.
#[derive(Debug)]
pub struct Program {
    pub images: Vec<LoadedImage>,
    pub entry_pc: u64,
    pub init_order: Vec<(usize, u64)>,
    /// Slid fixup locations and the values written, in plan order.
    pub fixups: Vec<(usize, u64, u64)>,
    /// Initializers actually run, in order, as (image, pc).
    pub inits_run: Vec<(usize, u64)>,
    init: InitState,
}

fn lerr(image: &str, kind: impl FnOnce(String) -> LoadError) -> LoadError {
    kind(image.to_string())
}

fn span_end(va: u64, len: u64) -> Option<u64> {
    va.checked_add(len)
}

#[derive(Default)]
struct Metadata<'a> {
    symtab: Option<&'a [u8]>,
    dysymtab: Option<&'a [u8]>,
    signature: Option<core::ops::Range<u64>>,
}

fn word(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
}

// TOC, modules, references, indirect symbols, external and local relocations.
const AUX_WIDTHS: [u64; 6] = [8, 56, 4, 4, 8, 8];

fn valid_dysymtab(sym: &[u8], dysym: &[u8], file_len: u64) -> Option<()> {
    if sym.len() != 24 || dysym.len() != 80 {
        return None;
    }
    // Widen both u32 fields before arithmetic (largest entry is 56 bytes).
    let fits = |cmd: &[u8], at: usize, width: u64, limit: u64| {
        let start = u64::from(word(&cmd[at..])?);
        let count = u64::from(word(&cmd[at + 4..])?);
        (start + count * width <= limit).then_some(())
    };
    fits(sym, 8, 16, file_len)?;
    fits(sym, 16, 1, file_len)?;
    let nsyms = u64::from(word(&sym[12..])?);
    for at in [8, 16, 24] {
        fits(dysym, at, 1, nsyms)?;
    }
    for (i, width) in AUX_WIDTHS.into_iter().enumerate() {
        fits(dysym, 32 + 8 * i, width, file_len)?;
    }
    Some(())
}

/// Check only intersections with the signature. Offsets are relative to
/// the command, widths are bytes per entry for the 64-bit Mach-O format.
fn disjoint_signature(mut commands: &[u8], signature: &core::ops::Range<u64>) -> Option<()> {
    if signature.is_empty() {
        return Some(());
    }
    while !commands.is_empty() {
        let size = word(commands.get(4..)?)? as usize;
        if size < 8 {
            return None;
        }
        let (command, rest) = commands.split_at_checked(size)?;
        commands = rest;
        let check = |at: usize, width: u64| {
            let start = u64::from(word(command.get(at..)?)?);
            let count = u64::from(word(command.get(at + 4..)?)?);
            let end = start + count * width; // u32 fields, width <= 56
            (count == 0 || end <= signature.start || start >= signature.end).then_some(())
        };
        match word(command)? {
            macho::LC_FUNCTION_STARTS
            | macho::LC_DATA_IN_CODE
            | macho::LC_SEGMENT_SPLIT_INFO
            | macho::LC_DYLD_EXPORTS_TRIE
            | macho::LC_DYLD_CHAINED_FIXUPS => check(8, 1)?,
            macho::LC_DYLD_INFO | macho::LC_DYLD_INFO_ONLY => {
                for at in (8..48).step_by(8) {
                    check(at, 1)?;
                }
            }
            macho::LC_SYMTAB => {
                check(8, 16)?; // nlist_64
                check(16, 1)?; // strings
            }
            macho::LC_DYSYMTAB => {
                for (i, width) in AUX_WIDTHS.into_iter().enumerate() {
                    check(32 + 8 * i, width)?;
                }
            }
            macho::LC_SEGMENT_64 => {
                for section in 0..word(command.get(64..)?)? as usize {
                    check(72 + section * 80 + 56, 8)?; // relocation_info
                }
            }
            _ => {}
        }
    }
    Some(())
}

/// A12 records IDs but discards command sizes. Walk only the declared command
/// area of the parsed image. Never interpret a UUID payload as a command.
fn valid_commands<'a>(bytes: &'a [u8], segments: &[macho::Segment]) -> Option<Metadata<'a>> {
    let mut metadata = Metadata::default();
    let mut seen_signature = false;
    let (header, rest) = bytes.split_at_checked(32)?;
    let count = word(&header[16..])?;
    let mut commands = rest.get(..word(&header[20..])? as usize)?;
    let area = commands;
    let mut seen_source = false;
    let mut seen_functions = false;
    let mut seen_data = false;
    let mut seen_split = false;
    let mut seen_uuid = false;
    for _ in 0..count {
        let cmd = word(commands)?;
        let size = word(commands.get(4..)?)? as usize;
        if size < 8 || size % 8 != 0 {
            return None;
        }
        let (command, rest) = commands.split_at_checked(size)?;
        commands = rest;
        if cmd == macho::LC_SYMTAB || cmd == macho::LC_DYSYMTAB {
            let slot = if cmd == macho::LC_SYMTAB {
                &mut metadata.symtab
            } else {
                &mut metadata.dysymtab
            };
            if slot.replace(command).is_some() {
                return None;
            }
            continue;
        }
        if cmd == macho::LC_UUID {
            if seen_uuid || size != 24 {
                return None;
            }
            seen_uuid = true;
            continue;
        }
        let seen = match cmd {
            macho::LC_CODE_SIGNATURE => &mut seen_signature,
            macho::LC_SOURCE_VERSION => &mut seen_source,
            macho::LC_FUNCTION_STARTS => &mut seen_functions,
            macho::LC_DATA_IN_CODE => &mut seen_data,
            macho::LC_SEGMENT_SPLIT_INFO => &mut seen_split,
            _ => continue,
        };
        if *seen || size != 16 {
            return None;
        }
        *seen = true;
        if cmd != macho::LC_SOURCE_VERSION {
            let offset = word(&command[8..])?;
            let end = u64::from(offset.checked_add(word(&command[12..])?)?);
            if cmd == macho::LC_CODE_SIGNATURE {
                metadata.signature = Some(u64::from(offset)..end);
            }
            let mut matches = segments.iter().filter(|s| s.name() == "__LINKEDIT");
            let segment = matches.next()?;
            // Reject ambiguous intervals. Empty ranges can sit at either boundary.
            if matches.next().is_some()
                || u64::from(offset) < segment.fileoff
                || end > segment.fileoff.checked_add(segment.filesize)?
                || end > bytes.len() as u64
            {
                return None;
            }
        }
    }
    if !commands.is_empty() {
        return None;
    }
    if let Some(signature) = &metadata.signature {
        disjoint_signature(area, signature)?;
    }
    Some(metadata)
}

// Segment copying supplies the template bytes. Require a single readable template
// and a contiguous descriptor array so C05 can register the image in one call.
fn handoff(
    li: &LoadedImage,
    tlv: &tirol_link_plan::PlannedTlv,
) -> Result<Option<TlvV0>, LoadError> {
    let bad = |why| LoadError::Image {
        image: li.path.clone(),
        why,
    };
    let Some(template) = &tlv.template else {
        return Ok(None);
    };
    let end =
        span_end(template.va, template.total_size).ok_or_else(|| bad("TLV template overflow"))?;
    if !li
        .mapped
        .iter()
        .any(|m| m.va <= template.va && end <= m.va + m.len && m.perm & 1 != 0)
    {
        return Err(bad("unmapped TLV template"));
    }
    let Some(first) = tlv.descriptors.first() else {
        return Ok(None);
    };
    let mut next = first.addr;
    for d in &tlv.descriptors {
        if d.addr != next {
            return Err(bad("noncontiguous TLV descriptors"));
        }
        next = span_end(next, tirol_link_plan::tlv::DESCRIPTOR_SIZE)
            .ok_or_else(|| bad("TLV descriptor overflow"))?;
        if d.addr < end && template.va < next {
            return Err(bad("TLV descriptor overlaps template"));
        }
    }
    Ok(Some(TlvV0 {
        descriptors: first.addr,
        count: tlv.descriptors.len() as u64,
        template: template.clone(),
    }))
}

/// Dependency policy shared by planning and loader validation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkProfile {
    Strict,
    Reexports,
    Upward,
    Weak,
    Aliases,
}

impl LinkProfile {
    pub fn plan<S: Store + ?Sized>(
        self,
        store: &S,
        req: &Request<'_>,
    ) -> Result<LinkPlan, PlanError> {
        match self {
            Self::Strict => tirol_link_plan::plan(store, req),
            Self::Reexports => tirol_link_plan::plan_with_reexports(store, req),
            Self::Upward => tirol_link_plan::plan_with_upward(store, req),
            Self::Weak => tirol_link_plan::plan_with_weak(store, req),
            Self::Aliases => tirol_link_plan::plan_with_aliases(store, req),
        }
    }
}

/// Resolve a startup function using the same re-export order as binding.
/// A missing root permits the startup's raw fallback. Once the root is
/// loaded, absence of the requested function is a launch failure.
pub fn plan_aliases_with_function<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
    image: &str,
    symbol: &str,
) -> Result<(LinkPlan, Option<u64>), LoadError> {
    let (plan, resolved) =
        tirol_link_plan::plan_with_lookup(store, req, image, symbol).map_err(LoadError::Plan)?;
    if !plan.images.iter().any(|im| im.path == image) {
        return Ok((plan, None));
    }
    let missing = || LoadError::NoSuchSymbol {
        image: image.to_string(),
        symbol: symbol.to_string(),
    };
    let (index, pc) = resolved.ok_or_else(missing)?;
    let provider = plan.images.get(index).ok_or_else(missing)?;
    // Require one complete arm64 instruction within the provider's
    // file-backed executable bytes, never a data export or page padding.
    if pc == 0
        || pc % 4 != 0
        || !provider.segments.iter().any(|s| {
            s.initprot & 4 != 0
                && pc
                    .checked_sub(s.va)
                    .and_then(|off| off.checked_add(4))
                    .is_some_and(|end| end <= s.filesize.min(s.vmsize))
        })
    {
        return Err(missing());
    }
    Ok((plan, Some(pc)))
}

fn validate<'a, S: Store + ?Sized>(
    profile: LinkProfile,
    plan: &LinkPlan,
    store: &'a S,
    page: u64,
    verified: Option<&enforce::Verified<'a, '_>>,
) -> Result<(Vec<LoadedImage>, Vec<&'a [u8]>), LoadError> {
    let verified_aliases = verified.is_some() && profile == LinkProfile::Aliases;
    let cpu = store.cpu_frames();
    if cpu && !(verified_aliases && store.large_store()) {
        return Err(LoadError::Image {
            image: String::new(),
            why: "CPU frames require verified large aliases",
        });
    }
    let image_limit = if verified_aliases && store.large_store() {
        LARGE_MAX_IMAGES
    } else {
        MAX_IMAGES
    };
    if plan.images.is_empty() || plan.images.len() > image_limit {
        return Err(LoadError::TooMany { what: "images" });
    }
    let limit = if cpu {
        tirol_link_plan::HOST_FIXUPS
    } else if !verified_aliases {
        MAX_FIXUPS
    } else if store.large_store() {
        LARGE_VERIFIED_ALIAS_FIXUPS
    } else {
        VERIFIED_ALIAS_FIXUPS
    };
    if plan.fixups.len() > limit {
        return Err(LoadError::TooMany { what: "fixups" });
    }
    let mut sources = Vec::new();
    let mut out: Vec<LoadedImage> = Vec::new();
    for (ii, im) in plan.images.iter().enumerate() {
        let p = im.path.as_str();
        let bytes = if ii == 0 {
            verified.map(|v| v.bytes()).or_else(|| store.get(p))
        } else {
            store.get(p)
        }
        .ok_or_else(|| {
            lerr(p, |image| LoadError::Image {
                image,
                why: "planned image absent from store",
            })
        })?;
        // The plan must describe these very bytes: same segment table.
        let img = macho::parse_dependency(bytes, cpu && ii != 0).map_err(|_| {
            lerr(p, |image| LoadError::Image {
                image,
                why: "bytes do not parse",
            })
        })?;
        // The aliases profile re-plans these exact bytes before mapping. Only
        // defer the mechanisms that A12 checks as part of the complete graph.
        let unsupported = if profile == LinkProfile::Aliases {
            use tirol_link_plan::Unsupported::*;
            img.unsupported.iter().find(|reason| match reason {
                WeakCoalescing | InitFuncOffsets => false,
                LoadCommand(macho::LC_ROUTINES_64) => img.routine.is_none(),
                Rpath | RelativeDylibPath => img.kind != macho::Kind::Executable,
                ReexportDylib | UpwardDylib | TlvVariablePointers => img.kind != macho::Kind::Dylib,
                _ => true,
            })
        } else if profile != LinkProfile::Strict && img.kind == macho::Kind::Dylib {
            img.unsupported.iter().find(|reason| match reason {
                tirol_link_plan::Unsupported::ReexportDylib => false,
                tirol_link_plan::Unsupported::UpwardDylib => profile == LinkProfile::Reexports,
                tirol_link_plan::Unsupported::WeakCoalescing => {
                    profile != LinkProfile::Weak
                        || img.dyld_info.is_none()
                        || img.flags & macho::MH_BINDS_TO_WEAK == 0
                }
                _ => true,
            })
        } else {
            img.unsupported.first()
        };
        if let Some(reason) = unsupported {
            return Err(LoadError::Plan(PlanError {
                image: p.to_string(),
                kind: tirol_link_plan::ErrorKind::Unsupported(reason.clone()),
                detail: String::new(),
            }));
        }
        // Check both sources so omitting a command cannot hide its diagnostic.
        for &cmd in img.ignored.iter().chain(&im.ignored) {
            if cpu
                && ii != 0
                && matches!(cmd, macho::LC_SUB_FRAMEWORK | macho::LC_SUB_CLIENT)
                && img.kind == macho::Kind::Dylib
                && img.ignored.contains(&macho::LC_CODE_SIGNATURE)
            {
                // A12 checked the command-local name. K08 checks the bytes below.
                continue;
            }
            if cmd == macho::LC_CODE_SIGNATURE {
                continue;
            }
            // Whole images slide together. Split-segment data is unused
            // outside shared-cache construction, but must be covered by K08.
            if cmd == macho::LC_SEGMENT_SPLIT_INFO
                && profile == LinkProfile::Aliases
                && verified.is_some()
                && img.kind == macho::Kind::Dylib
                && img.ignored.contains(&macho::LC_CODE_SIGNATURE)
            {
                continue;
            }
            if !MEASURED_IGNORED.contains(&cmd) {
                return Err(LoadError::UnsupportedCommand {
                    image: p.to_string(),
                    cmd,
                });
            }
        }
        let Some(metadata) =
            valid_commands(bytes, &img.segments).filter(|_| img.ignored == im.ignored)
        else {
            return Err(LoadError::Image {
                image: p.to_string(),
                why: "ignored commands differ or invalid metadata",
            });
        };
        if metadata.signature.is_some()
            && ii != 0
            && verified.is_some()
            && profile == LinkProfile::Aliases
        {
            enforce::Verified::check(bytes, p, &mut Report::default(), cpu)?;
        } else if metadata.signature.is_some() && !(ii == 0 && verified.is_some()) {
            return Err(LoadError::UnsupportedCommand {
                image: p.to_string(),
                cmd: macho::LC_CODE_SIGNATURE,
            });
        }
        if let Some(dysym) = metadata.dysymtab {
            if metadata
                .symtab
                .and_then(|sym| valid_dysymtab(sym, dysym, bytes.len() as u64))
                .is_none()
            {
                return Err(LoadError::Image {
                    image: p.to_string(),
                    why: "invalid LC_DYSYMTAB or backing LC_SYMTAB",
                });
            }
        }
        let same = img.segments.len() == im.segments.len()
            && img.segments.iter().zip(&im.segments).all(|(a, b)| {
                a.vmaddr.checked_add(im.slide) == Some(b.va)
                    && a.name() == b.name
                    && a.vmsize == b.vmsize
                    && a.fileoff == b.fileoff
                    && a.filesize == b.filesize
                    && a.initprot == b.initprot
                    && a.maxprot == b.maxprot
            });
        if !same || (ii == 0) != (im.kind == "executable") {
            return Err(lerr(p, |image| LoadError::Image {
                image,
                why: "plan does not match image bytes",
            }));
        }
        let mut li = LoadedImage {
            path: im.path.clone(),
            slide: im.slide,
            base: im.base,
            mapped: Vec::new(),
            reserved: Vec::new(),
            tlv_v0: None,
            signature: metadata.signature,
        };
        for s in &im.segments {
            let bad = |why| {
                Err(LoadError::UnsupportedSegment {
                    image: p.to_string(),
                    segment: s.name.clone(),
                    why,
                })
            };
            if s.vmsize == 0 {
                if s.filesize != 0 {
                    return bad("file bytes in an empty segment");
                }
                continue;
            }
            let partial_ok = s.name == "__LINKEDIT" && s.initprot != 0;
            if s.va % page != 0 || (!partial_ok && s.vmsize % page != 0) {
                return bad("segment not aligned to the translation granule");
            }
            let Some(len) = s.vmsize.checked_next_multiple_of(page) else {
                return bad("segment size overflow");
            };
            if span_end(s.va, len).is_none_or(|e| e > USER_VA_END) {
                return bad("segment outside user VA");
            }
            let file_end = s.fileoff.checked_add(s.filesize);
            if s.filesize > s.vmsize || file_end.is_none_or(|e| e > bytes.len() as u64) {
                return bad("segment file bytes outside the image");
            }
            if s.initprot & !7 != 0 || s.maxprot & !7 != 0 || s.initprot & !s.maxprot != 0 {
                return bad("protection bits outside R/W/X or above maximum");
            }
            if s.initprot == 0 {
                if s.maxprot != 0 || s.filesize != 0 {
                    return bad("reserved segment with bytes or a maximum protection");
                }
                li.reserved.push((s.va, s.vmsize));
                continue;
            }
            let perm = Perm::from_bits(s.initprot as u8);
            let max = Perm::from_bits(s.maxprot as u8);
            if perm.is_err() || max.is_err() {
                return bad("protection rejected by A06 (W+X, or W/X without R)");
            }
            li.mapped.push(Mapped {
                name: s.name.clone(),
                va: s.va,
                len: s.vmsize,
                perm: s.initprot as u8,
            });
        }
        if li.mapped.is_empty() {
            return Err(lerr(p, |image| LoadError::Image {
                image,
                why: "image maps nothing",
            }));
        }
        // All starts are page-aligned, so no other segment can start in
        // final-page padding. Logical and rounded overlap tests are equivalent.
        let mine = li
            .mapped
            .iter()
            .map(|m| (m.va, m.len))
            .chain(li.reserved.iter().copied());
        for (va, len) in mine.collect::<Vec<_>>() {
            for other in &out {
                let theirs = other
                    .mapped
                    .iter()
                    .map(|m| (m.va, m.len))
                    .chain(other.reserved.iter().copied());
                for (ova, olen) in theirs {
                    if va < ova.saturating_add(olen) && ova < va.saturating_add(len) {
                        return Err(LoadError::Overlap {
                            image: p.to_string(),
                            other: other.path.clone(),
                        });
                    }
                }
            }
        }
        sources.push(bytes);
        let has_tlv = img.flags & macho::MH_HAS_TLV_DESCRIPTORS != 0
            || img.sections.iter().any(|s| {
                matches!(
                    s.ty,
                    macho::S_THREAD_LOCAL_REGULAR
                        | macho::S_THREAD_LOCAL_ZEROFILL
                        | macho::S_THREAD_LOCAL_VARIABLES
                )
            });
        if has_tlv != im.tlv.is_some() {
            return Err(LoadError::Image {
                image: p.to_string(),
                why: "TLV presence differs from image",
            });
        }
        if let Some(tlv) = &im.tlv {
            li.tlv_v0 = handoff(&li, tlv)?;
        }
        out.push(li);
    }
    Ok((out, sources))
}

fn writable_slot(li: &LoadedImage, addr: u64) -> bool {
    li.mapped.iter().any(|m| {
        m.perm & 2 != 0 && addr >= m.va && span_end(addr, PTR).is_some_and(|e| e <= m.va + m.len)
    })
}

fn points_into(li: &LoadedImage, v: u64) -> bool {
    li.mapped.iter().any(|m| v >= m.va && v < m.va + m.len)
}

/// Check every fixup independently of the planner: it must write one aligned pointer
/// inside a writable mapped segment of its own image, and the value must point into a
/// mapped segment of the image it names (its own for a rebase, the source image for a
/// bind), or be zero for an unresolved weak import.
fn check_fixups(
    profile: LinkProfile,
    plan: &LinkPlan,
    imgs: &[LoadedImage],
) -> Result<(), LoadError> {
    let esc = |addr, why| Err(LoadError::FixupEscape { addr, why });
    let mut seen: Vec<u64> = Vec::with_capacity(plan.fixups.len());
    for f in &plan.fixups {
        let Some(li) = imgs.get(f.image) else {
            return esc(f.addr, "fixup names an image that is not loaded");
        };
        if f.addr % PTR != 0 {
            return esc(f.addr, "misaligned pointer");
        }
        if !writable_slot(li, f.addr) {
            return esc(
                f.addr,
                "location outside a writable mapped segment of its image",
            );
        }
        seen.push(f.addr);
        match &f.action {
            Action::Rebase { value } => {
                // The recomputed aliases plan validates C++ RTTI markers and
                // executable chained data tags. Check the underlying address
                // and preserve the original marker in guest memory.
                let target = if profile == LinkProfile::Aliases {
                    *value & !(1u64 << 63)
                } else {
                    *value
                };
                if !points_into(li, target) {
                    return esc(f.addr, "rebase value outside its own mapped image");
                }
            }
            Action::Bind {
                from,
                resolved,
                value,
                weak_import,
                ..
            } => {
                if !resolved {
                    if !weak_import || *value != 0 {
                        return esc(f.addr, "unresolved bind that is not a weak import at 0");
                    }
                    continue;
                }
                let Some(src) = from.and_then(|t| imgs.get(t)) else {
                    return esc(f.addr, "bind source image is not loaded");
                };
                if !points_into(src, *value) {
                    return esc(f.addr, "bind value outside its source image");
                }
            }
        }
    }
    seen.sort_unstable();
    if seen.windows(2).any(|w| w[0] == w[1]) {
        return esc(0, "two fixups write the same location");
    }
    Ok(())
}

/// Plan with A12 and load. `store` is used for planning and for the bytes copied in.
#[allow(clippy::too_many_arguments)]
pub fn plan_and_load<S: Store + ?Sized, const P: usize>(
    store: &S,
    req: &Request<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Program, LoadError> {
    let plan = tirol_link_plan::plan(store, req).map_err(LoadError::Plan)?;
    load(&plan, store, space, frames, mem, hw)
}

/// Map every image of `plan` into `space` and apply its fixups. All checks run before the
/// first mapping. If an A06 operation fails afterwards, the space holds partial mappings
/// and the caller must destroy it; nothing in it may run.
pub fn load<S: Store + ?Sized, const P: usize>(
    plan: &LinkPlan,
    store: &S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Program, LoadError> {
    load_profile(
        LinkProfile::Strict,
        plan,
        store,
        space,
        frames,
        mem,
        hw,
        None,
    )
}

/// Like [`load`], with C05's measured LC_DYSYMTAB metadata. Pass the intact
/// A12 plan. Unverified signatures are refused.
pub fn load_c05<S: Store + ?Sized, const P: usize>(
    plan: &LinkPlan,
    store: &S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Program, LoadError> {
    load_profile(
        LinkProfile::Strict,
        plan,
        store,
        space,
        frames,
        mem,
        hw,
        None,
    )
}

/// In every extended profile, re-plan every bind against the store to verify that
/// its final provider is reachable through the original umbrella ordinal.
pub fn load_c05_profile<S: Store + ?Sized, const P: usize>(
    profile: LinkProfile,
    plan: &LinkPlan,
    store: &S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Program, LoadError> {
    load_profile(profile, plan, store, space, frames, mem, hw, None)
}

pub fn load_c05_enforced<'a, S: Store + ?Sized, const P: usize>(
    plan: &LinkPlan,
    store: &'a S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    report: &mut Report,
) -> Result<(Program, Pending<'a>), LoadError> {
    load_c05_enforced_profile(
        LinkProfile::Strict,
        plan,
        store,
        space,
        frames,
        mem,
        hw,
        report,
    )
}

/// Verify the signed main before mapping. Only the aliases profile also
/// verifies signed dependencies, without granting them the main's identity.
#[allow(clippy::too_many_arguments)]
pub fn load_c05_enforced_profile<'a, S: Store + ?Sized, const P: usize>(
    profile: LinkProfile,
    plan: &LinkPlan,
    store: &'a S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    report: &mut Report,
) -> Result<(Program, Pending<'a>), LoadError> {
    *report = Report::default();
    let main = plan.images.first().ok_or(LoadError::TooMany {
        what: "missing main",
    })?;
    let bytes = store.get(&main.path).ok_or_else(|| LoadError::Image {
        image: main.path.clone(),
        why: "missing main",
    })?;
    let mut verified = enforce::Verified::check(bytes, &main.path, report, false)?;
    let program = load_profile(
        profile,
        plan,
        store,
        space,
        frames,
        mem,
        hw,
        Some(&mut verified),
    )?;
    let text = main
        .segments
        .iter()
        .filter(|s| s.initprot & 4 != 0)
        .map(|s| (s.va, s.filesize, s.fileoff))
        .collect();
    Ok((program, lifecycle::Pending(verified.process, text)))
}

// Keep the exact slices validated for mapping while retaining visibility of
// earlier run-path candidates omitted from an externally supplied plan.
struct LoadStore<'a, S: ?Sized> {
    plan: &'a LinkPlan,
    sources: &'a [&'a [u8]],
    store: &'a S,
}

impl<S: Store + ?Sized> Store for LoadStore<'_, S> {
    fn cpu_frames(&self) -> bool {
        self.store.cpu_frames()
    }
    fn large_store(&self) -> bool {
        self.store.large_store()
    }

    fn get(&self, path: &str) -> Option<&[u8]> {
        match self.plan.images.iter().position(|im| im.path == path) {
            Some(i) => Some(self.sources[i]),
            None => self.store.get(path),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn load_profile<S: Store + ?Sized, const P: usize>(
    profile: LinkProfile,
    plan: &LinkPlan,
    store: &S,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    mut verified: Option<&mut enforce::Verified<'_, '_>>,
) -> Result<Program, LoadError> {
    let page = space.granule().size();
    let (imgs, sources) = validate(profile, plan, store, page, verified.as_deref())?;
    // An externally supplied plan can drop a thunk or forge its value in both
    // records. Re-resolve against the immutable store before trusting TLV ranges.
    // validate already checked the image count, including wide signed plans.
    if profile != LinkProfile::Strict || plan.images.iter().any(|im| im.tlv.is_some()) {
        let slides: Vec<_> = plan
            .images
            .iter()
            .map(|im| (im.path.as_str(), im.slide))
            .collect();
        let req = Request {
            main: &plan.images[0].path,
            slides: &slides,
        };
        let pinned = LoadStore {
            plan,
            sources: &sources,
            store,
        };
        let expected = profile.plan(&pinned, &req).map_err(LoadError::Plan)?;
        if expected != *plan {
            return Err(LoadError::Image {
                image: req.main.to_string(),
                why: if profile != LinkProfile::Strict {
                    "profile plan differs from store"
                } else {
                    "TLV plan differs from store"
                },
            });
        }
    }
    check_fixups(profile, plan, &imgs)?;
    for (ii, pi) in plan.init_order.iter().enumerate() {
        let (img, pc) = *pi;
        let ok = imgs.get(img).is_some_and(|li| {
            pc % 4 == 0
                && li
                    .mapped
                    .iter()
                    .any(|m| m.perm & 4 != 0 && pc >= m.va && pc < m.va + m.len)
        });
        if !ok || plan.init_order[..ii].contains(pi) {
            return Err(LoadError::Image {
                image: imgs.get(img).map(|l| l.path.clone()).unwrap_or_default(),
                why: "initializer outside executable code or listed twice",
            });
        }
    }

    for (i, (im, li)) in plan.images.iter().zip(&imgs).enumerate() {
        let bytes = sources[i];
        let merr = |op, err| LoadError::Memory {
            image: li.path.clone(),
            op,
            err,
        };
        for s in im
            .segments
            .iter()
            .filter(|s| s.vmsize != 0 && s.initprot != 0)
        {
            let perm = Perm::from_bits(s.initprot as u8).map_err(|e| merr("perm", e))?;
            let max = Perm::from_bits(s.maxprot as u8).map_err(|e| merr("perm", e))?;
            // validate checked this round-up and the resulting user VA end.
            let len = s.vmsize.next_multiple_of(page);
            space
                .map_zeroed(
                    frames,
                    mem,
                    hw,
                    s.va,
                    len,
                    if verified.is_some() && perm.exec() {
                        Perm::R
                    } else {
                        perm
                    },
                    max,
                )
                .map_err(|e| merr("map", e))?;
            let (off, n) = (s.fileoff as usize, s.filesize as usize);
            space
                .kernel_write(mem, hw, s.va, &bytes[off..off + n])
                .map_err(|e| merr("copy", e))?;
        }
        // A zerofill section may fall inside the segment's copied file prefix.
        // Clear only that intersection. A06 already zeroed the virtual tail.
        if let Some(tlv) = &im.tlv {
            for bss in &tlv.bss {
                for seg in &im.segments {
                    let mut va = bss.va.max(seg.va);
                    let end = (bss.va + bss.size).min(seg.va + seg.filesize);
                    while va < end {
                        let n = (end - va).min(256);
                        space
                            .kernel_write(mem, hw, va, &[0; 256][..n as usize])
                            .map_err(|e| merr("TLV zerofill", e))?;
                        va += n;
                    }
                }
            }
        }
    }
    let mut fixups = Vec::with_capacity(plan.fixups.len());
    for f in &plan.fixups {
        let value = match &f.action {
            Action::Rebase { value } => *value,
            Action::Bind { value, .. } => *value,
        };
        space
            .kernel_write(mem, hw, f.addr, &value.to_le_bytes())
            .map_err(|err| LoadError::Memory {
                image: imgs[f.image].path.clone(),
                op: "fixup",
                err,
            })?;
        fixups.push((f.image, f.addr, value));
    }
    if let Some(v) = verified.as_mut() {
        v.compare(plan, space, mem)?;
        if profile == LinkProfile::Aliases {
            // Compare every dependency against the exact validated source
            // before publishing any executable page.
            for (image, bytes) in plan.images.iter().zip(&sources).skip(1) {
                enforce::compare_text(image, bytes, space, mem)?;
            }
        }
        for im in &plan.images {
            for s in im
                .segments
                .iter()
                .filter(|s| s.initprot & 4 != 0 && s.vmsize != 0)
            {
                space
                    .protect(hw, s.va, s.vmsize, Perm::RX)
                    .map_err(|err| LoadError::Memory {
                        image: im.path.clone(),
                        op: "publish text",
                        err,
                    })?;
            }
        }
    }
    Ok(Program {
        images: imgs,
        entry_pc: plan.entry_pc,
        init_order: plan.init_order.clone(),
        fixups,
        inits_run: Vec::new(),
        init: InitState::Pending,
    })
}

impl Program {
    /// Run every initializer once, dependencies first. A second call, or a call after an
    /// initializer faulted, returns [`LoadError::AlreadyInitialized`] and runs nothing.
    pub fn run_initializers(&mut self, cpu: &mut impl Cpu) -> Result<(), LoadError> {
        if self.init != InitState::Pending {
            return Err(LoadError::AlreadyInitialized);
        }
        self.init = InitState::Started;
        for &(image, pc) in &self.init_order {
            self.inits_run.push((image, pc));
            cpu.call(pc, &[])
                .map_err(|fault| LoadError::InitFault { image, pc, fault })?;
        }
        self.init = InitState::Done;
        Ok(())
    }

    pub fn initialized(&self) -> bool {
        self.init == InitState::Done
    }

    /// Slid address of an exported symbol of a loaded image (two-level: image and name).
    pub fn lookup<S: Store + ?Sized>(
        &self,
        store: &S,
        image: &str,
        symbol: &str,
    ) -> Result<u64, LoadError> {
        let none = || LoadError::NoSuchSymbol {
            image: image.to_string(),
            symbol: symbol.to_string(),
        };
        let li = self
            .images
            .iter()
            .find(|l| l.path == image)
            .ok_or_else(none)?;
        let bytes = store.get(image).ok_or_else(none)?;
        let img = macho::parse(bytes).map_err(|_| none())?;
        let blob = img
            .dyld_info
            .map(|d| d.export)
            .or(img.exports_trie)
            .unwrap_or_default();
        let (o, n) = (blob.off as usize, blob.size as usize);
        let t = bytes.get(o..o.saturating_add(n)).ok_or_else(none)?;
        let ex = trie::exports(t, o as u64).map_err(|_| none())?;
        let e = ex.iter().find(|e| e.name == symbol).ok_or_else(none)?;
        if e.absolute {
            return Err(none());
        }
        let v = li.base.checked_add(e.offset).ok_or_else(none)?;
        if !points_into(li, v) {
            return Err(none());
        }
        Ok(v)
    }

    /// Call guest code after initialization.
    pub fn call(&self, cpu: &mut impl Cpu, pc: u64, args: &[u64]) -> Result<u64, LoadError> {
        if self.init != InitState::Done {
            return Err(LoadError::NotInitialized);
        }
        cpu.call(pc, args)
            .map_err(|fault| LoadError::CallFault { pc, fault })
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the L04 build, see README"]
fn l04_signature_metadata() {
    extern crate std;
    let bytes = std::fs::read("target/l04/libsystem_kernel.dylib").unwrap();
    let img = macho::parse(&bytes).unwrap();
    let range = valid_commands(&bytes, &img.segments)
        .unwrap()
        .signature
        .unwrap();
    std::eprintln!("L04 signature {range:?}");
    assert!(!range.is_empty());
    assert_eq!(range.end, bytes.len() as u64);
}
