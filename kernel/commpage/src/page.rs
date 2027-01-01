//! Build the two commpage frames from measured guest facts.

use crate::caps::{self, IdRegs};
use crate::layout::{self as l, Field};

/// Facts the kernel measured at boot. Nothing here is copied from a Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub id: IdRegs,
    /// `ID_AA64MMFR0_EL1`, for the 16 KiB granule check.
    pub mmfr0: u64,
    /// `CTR_EL0`, for the smallest data cache line.
    pub ctr: u64,
    /// CPUs from the device tree.
    pub ncpu: u32,
    /// RAM from the device tree.
    pub memsize: u64,
}

/// Why a page could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildError {
    /// `ID_AA64MMFR0_EL1.TGran16` is 0: the 16 KiB profile cannot run here.
    Granule16Absent,
    /// No CPU, no RAM, or more CPUs than the one-byte fields hold.
    BadCounts,
}

impl Facts {
    pub fn dcache_line(&self) -> u32 {
        4 << ((self.ctr >> 16) & 0xf)
    }
    pub fn page_shift(&self) -> Result<u8, BuildError> {
        if (self.mmfr0 >> 20) & 0xf == 0 {
            return Err(BuildError::Granule16Absent);
        }
        Ok(14)
    }
}

/// Time values the kernel owns. All Tirol choices, documented in the README.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeInit {
    /// Added to the counter to form `mach_absolute_time` (Tirol: 0, so absolute = CNTVCT).
    pub timebase_offset: u64,
    /// Time asleep, in absolute units (Tirol never sleeps: 0).
    pub cont_timebase: u64,
    /// Boot time in Unix microseconds, from the RTC at boot; 0 when there is no RTC.
    pub boottime_usec: u64,
}

pub const AREA: usize = l::AREA;

/// The format-defined part of both pages. The kernel copies each into a zeroed 16 KiB frame.
#[derive(Clone, PartialEq, Eq)]
pub struct Pages {
    pub rw: [u8; AREA],
    pub ro: [u8; AREA],
}

fn put(p: &mut [u8; AREA], f: Field, v: u64) {
    let b = v.to_le_bytes();
    p[f.off..f.off + f.size].copy_from_slice(&b[..f.size]);
}

/// Read a field back (little endian).
pub fn get(p: &[u8], f: Field) -> u64 {
    let mut b = [0u8; 8];
    b[..f.size.min(8)].copy_from_slice(&p[f.off..f.off + f.size.min(8)]);
    u64::from_le_bytes(b)
}

pub fn build(facts: &Facts, t: &TimeInit) -> Result<Pages, BuildError> {
    let shift = facts.page_shift()?;
    if facts.ncpu == 0 || facts.ncpu > 255 || facts.memsize == 0 {
        return Err(BuildError::BadCounts);
    }
    let line = facts.dcache_line();
    let caps = caps::capabilities(&facts.id, facts.ncpu, line);
    let mut rw = [0u8; AREA];
    rw[..16].copy_from_slice(l::SIGNATURE);
    put(&mut rw, l::CPU_CAPABILITIES64, caps);
    put(&mut rw, l::VERSION, u64::from(l::THIS_VERSION));
    // The 32-bit word carries the CPU count in its byte 2, which is NCPUS.
    put(&mut rw, l::CPU_CAPABILITIES, caps & 0xffff_ffff);
    put(&mut rw, l::USER_PAGE_SHIFT_32_LEGACY, u64::from(shift));
    put(&mut rw, l::USER_PAGE_SHIFT_64_LEGACY, u64::from(shift));
    put(&mut rw, l::CACHE_LINESIZE, u64::from(line));
    put(&mut rw, l::CPU_CLUSTERS, 1);
    let n = u64::from(facts.ncpu);
    #[cfg(not(feature = "wrong-offset"))]
    put(&mut rw, l::ACTIVE_CPUS, n);
    #[cfg(feature = "wrong-offset")]
    {
        // Negative control: active CPUs one byte late, over PHYSICAL_CPUS.
        let late = Field {
            off: l::ACTIVE_CPUS.off + 1,
            ..l::ACTIVE_CPUS
        };
        put(&mut rw, late, n);
    }
    put(&mut rw, l::PHYSICAL_CPUS, n);
    put(&mut rw, l::LOGICAL_CPUS, n);
    put(&mut rw, l::KERNEL_PAGE_SHIFT_LEGACY, u64::from(shift));
    put(&mut rw, l::MEMORY_SIZE, facts.memsize);
    // CPUFAMILY stays 0: Tirol states no Apple CPU family (as F02's hw.cpufamily).
    put(&mut rw, l::TIMEBASE_OFFSET, t.timebase_offset);
    put(&mut rw, l::USER_TIMEBASE, u64::from(l::USER_TIMEBASE_SPEC));
    // No separate always-on clock: continuous time = CONT_TIMEBASE + absolute.
    put(&mut rw, l::CONT_HWCLOCK, 0);
    put(&mut rw, l::CONT_TIMEBASE, t.cont_timebase);
    put(&mut rw, l::BOOTTIME_USEC, t.boottime_usec);
    // APPROX_TIME is not maintained, so it is advertised as unsupported.
    put(&mut rw, l::APPROX_TIME_SUPPORTED, 0);
    // CPU_TO_CLUSTER: every CPU in cluster 0 (already zero).
    let mut ro = [0u8; AREA];
    put(&mut ro, l::RO_USER_PAGE_SHIFT_32, u64::from(shift));
    put(&mut ro, l::RO_USER_PAGE_SHIFT_64, u64::from(shift));
    put(&mut ro, l::RO_KERNEL_PAGE_SHIFT, u64::from(shift));
    Ok(Pages { rw, ro })
}

/// Kernel-side update of the fields that change at run time.
pub fn set_timebase_offset(rw: &mut [u8; AREA], v: u64) {
    put(rw, l::TIMEBASE_OFFSET, v);
}
pub fn set_cont_timebase(rw: &mut [u8; AREA], v: u64) {
    put(rw, l::CONT_TIMEBASE, v);
}

impl core::fmt::Debug for Pages {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Pages { .. }")
    }
}
