//! Commpage placement and field offsets for 64-bit arm64 processes.
//!
//! Interface facts observed in xnu-12377.121.6 (APSL-2.0, see PROVENANCE.json); no header text
//! is copied. Offsets are from the start of the page they live in. `probe.py` checks a built
//! page against its own independent table in `vectors/layout.json`, not against these consts.

/// Kernel-writable commpage (read-only to EL0).
pub const RW_BASE: u64 = 0x0000_000F_FFFF_C000;
/// Read-only commpage (newer libSystem reads the page shifts here).
pub const RO_BASE: u64 = 0x0000_000F_FFFF_4000;
/// Region the commpage tables are nested in; user mappings must stay out of it.
pub const NEST_START: u64 = 0x0000_000F_C000_0000;
pub const NEST_SIZE: u64 = 0x4000_0000;
/// Bytes of each page the format defines (the rest of a 16 KiB page stays zero).
pub const AREA: usize = 0x1000;

pub const SIGNATURE: &[u8; 16] = b"commpage 64-bit\0";
pub const THIS_VERSION: u16 = 3;

/// `USER_TIMEBASE` values.
pub const USER_TIMEBASE_NONE: u8 = 0;
pub const USER_TIMEBASE_SPEC: u8 = 1;

/// One field: offset in its page and width in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub off: usize,
    pub size: usize,
}

const fn f(name: &'static str, off: usize, size: usize) -> Field {
    Field { name, off, size }
}

// RW page.
pub const SIGNATURE_F: Field = f("signature", 0x000, 16);
pub const CPU_CAPABILITIES64: Field = f("cpu_capabilities64", 0x010, 8);
pub const VERSION: Field = f("version", 0x01E, 2);
/// Low 32 bits of the capabilities; its byte 2 is the CPU count (`NCPUS`, 0x022).
pub const CPU_CAPABILITIES: Field = f("cpu_capabilities", 0x020, 4);
pub const NCPUS: Field = f("ncpus", 0x022, 1);
pub const USER_PAGE_SHIFT_32_LEGACY: Field = f("user_page_shift_32_legacy", 0x024, 1);
pub const USER_PAGE_SHIFT_64_LEGACY: Field = f("user_page_shift_64_legacy", 0x025, 1);
pub const CACHE_LINESIZE: Field = f("cache_linesize", 0x026, 2);
pub const CPU_CLUSTERS: Field = f("cpu_clusters", 0x02F, 1);
pub const MEMORY_PRESSURE: Field = f("memory_pressure", 0x030, 4);
pub const ACTIVE_CPUS: Field = f("active_cpus", 0x034, 1);
pub const PHYSICAL_CPUS: Field = f("physical_cpus", 0x035, 1);
pub const LOGICAL_CPUS: Field = f("logical_cpus", 0x036, 1);
pub const KERNEL_PAGE_SHIFT_LEGACY: Field = f("kernel_page_shift_legacy", 0x037, 1);
pub const MEMORY_SIZE: Field = f("memory_size", 0x038, 8);
pub const CPUFAMILY: Field = f("cpufamily", 0x080, 4);
pub const DEV_FIRM_LEGACY: Field = f("dev_firm_legacy", 0x084, 4);
pub const TIMEBASE_OFFSET: Field = f("timebase_offset", 0x088, 8);
pub const USER_TIMEBASE: Field = f("user_timebase", 0x090, 1);
pub const CONT_HWCLOCK: Field = f("cont_hwclock", 0x091, 1);
pub const CONT_TIMEBASE: Field = f("cont_timebase", 0x098, 8);
pub const BOOTTIME_USEC: Field = f("boottime_usec", 0x0A0, 8);
pub const CONT_HW_TIMEBASE: Field = f("cont_hw_timebase", 0x0A8, 8);
pub const APPROX_TIME: Field = f("approx_time", 0x0C0, 8);
pub const APPROX_TIME_SUPPORTED: Field = f("approx_time_supported", 0x0C8, 1);
pub const CPU_TO_CLUSTER: Field = f("cpu_to_cluster", 0x200, 256);

// RO page.
pub const RO_USER_PAGE_SHIFT_32: Field = f("ro_user_page_shift_32", 0x024, 1);
pub const RO_USER_PAGE_SHIFT_64: Field = f("ro_user_page_shift_64", 0x025, 1);
pub const RO_KERNEL_PAGE_SHIFT: Field = f("ro_kernel_page_shift", 0x037, 1);
pub const RO_DEV_FIRM: Field = f("ro_dev_firm", 0x084, 4);

/// Every RW field Tirol writes, in offset order (for listing and overlap tests).
pub const RW_FIELDS: &[Field] = &[
    SIGNATURE_F,
    CPU_CAPABILITIES64,
    VERSION,
    CPU_CAPABILITIES,
    USER_PAGE_SHIFT_32_LEGACY,
    USER_PAGE_SHIFT_64_LEGACY,
    CACHE_LINESIZE,
    CPU_CLUSTERS,
    MEMORY_PRESSURE,
    ACTIVE_CPUS,
    PHYSICAL_CPUS,
    LOGICAL_CPUS,
    KERNEL_PAGE_SHIFT_LEGACY,
    MEMORY_SIZE,
    CPUFAMILY,
    DEV_FIRM_LEGACY,
    TIMEBASE_OFFSET,
    USER_TIMEBASE,
    CONT_HWCLOCK,
    CONT_TIMEBASE,
    BOOTTIME_USEC,
    CONT_HW_TIMEBASE,
    APPROX_TIME,
    APPROX_TIME_SUPPORTED,
    CPU_TO_CLUSTER,
];

pub const RO_FIELDS: &[Field] = &[
    RO_USER_PAGE_SHIFT_32,
    RO_USER_PAGE_SHIFT_64,
    RO_KERNEL_PAGE_SHIFT,
    RO_DEV_FIRM,
];
