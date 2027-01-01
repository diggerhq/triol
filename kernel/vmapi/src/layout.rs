//! Address-space layout facts of the reference profile (thin arm64 macOS user process).
//!
//! Each constant says where it comes from. `Basis::Source` facts were read from the pinned
//! xnu-12377.121.6 sources or A02's `spec/arm64/facts.json`; `Basis::Tirol` values are project
//! choices with no reference claim.

/// Where a layout value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Published reference source (xnu-12377.121.6) or an A02 fact citing it.
    Source,
    /// A Tirol project choice. Not a claim about macOS.
    Tirol,
}

/// Layout of one user address space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Translation granule shift (14 = 16 KiB).
    pub page_shift: u32,
    /// End of the hard page zero: nothing below this is ever mapped for the user.
    pub pagezero_end: u64,
    /// Exclusive top of user VA.
    pub user_max: u64,
    /// Commpage span `[start, end)`. Reserved; never mapped by F02 (see README).
    pub commpage: (u64, u64),
    /// First address tried by `mmap` without a hint.
    pub mmap_base: u64,
    /// Default initial stack top.
    pub stack_top: u64,
}

/// A02 `image.pagezero`: an arm64 executable maps a hard page zero over the low 4 GiB.
pub const PAGEZERO_END: u64 = 0x1_0000_0000;
/// xnu `osfmk/mach/arm/vm_param.h`: `MACH_VM_MAX_ADDRESS_RAW` for `XNU_PLATFORM_MacOSX`.
pub const MACOS_USER_MAX: u64 = 0x0000_7FFF_FE00_0000;
/// xnu `osfmk/arm/cpu_capabilities.h`: `_COMM_PAGE64_BASE_ADDRESS`.
pub const COMMPAGE_BASE: u64 = 0x0000_000F_FFFF_C000;
/// A02 `stack.top`.
pub const STACK_TOP: u64 = 0x1_6FE0_0000;
/// Tirol choice: anonymous mappings without a hint start here, above the stack and image
/// region. macOS places them by its own map-range policy, which this does not model.
pub const TIROL_MMAP_BASE: u64 = 0x3_0000_0000;

/// The reference profile with 16 KiB pages.
pub const MACOS_ARM64_16K: Profile = Profile {
    page_shift: 14,
    pagezero_end: PAGEZERO_END,
    user_max: MACOS_USER_MAX,
    commpage: (COMMPAGE_BASE, COMMPAGE_BASE + 0x4000),
    mmap_base: TIROL_MMAP_BASE,
    stack_top: STACK_TOP,
};

/// Basis of each `Profile` field, in declaration order, for the vector and README.
pub const BASIS: [(&str, Basis); 6] = [
    ("page_shift", Basis::Source),
    ("pagezero_end", Basis::Source),
    ("user_max", Basis::Source),
    ("commpage", Basis::Source),
    ("mmap_base", Basis::Tirol),
    ("stack_top", Basis::Source),
];

impl Profile {
    pub fn page_size(&self) -> u64 {
        1 << self.page_shift
    }
    /// True when `[va, end)` overlaps the commpage.
    pub fn hits_commpage(&self, va: u64, end: u64) -> bool {
        va < self.commpage.1 && self.commpage.0 < end
    }
}
