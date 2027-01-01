//! Guest-native platform values, derived from registers and the device tree the kernel
//! actually sees. Never a copy of a Mac's values.

use crate::layout::Profile;

/// Platform facts for `sysctl` and the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    /// Translation granule shift in use (14 for the 16 KiB profile).
    pub page_shift: u32,
    /// CPUs the kernel runs (v0: exactly one).
    pub ncpu: u32,
    /// RAM size from the boot information.
    pub memsize: u64,
    /// Smallest data cache line, from `CTR_EL0.DminLine`.
    pub dcache_line: u32,
    /// Generic-timer frequency, from `CNTFRQ_EL0`.
    pub counter_hz: u64,
}

/// Why a platform record was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformError {
    /// `ID_AA64MMFR0_EL1.TGran16` says the 16 KiB granule is absent. A 4 KiB run is a
    /// different profile and cannot satisfy this one.
    Granule16Absent,
    /// The profile asks for a granule this code does not model.
    GranuleUnsupported,
    /// `CNTFRQ_EL0` is zero: no usable timebase.
    NoCounterFrequency,
    /// No CPU or no RAM reported.
    Empty,
}

/// Raw inputs, as read by the kernel at boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raw {
    pub ctr_el0: u64,
    pub id_aa64mmfr0_el1: u64,
    pub cntfrq_el0: u64,
    pub ncpu: u32,
    pub memsize: u64,
}

/// `ID_AA64MMFR0_EL1.TGran16`, bits [23:20]: 0 absent, 1 present, 2 present with 52-bit.
pub fn tgran16_supported(mmfr0: u64) -> bool {
    matches!((mmfr0 >> 20) & 0xf, 1 | 2)
}

/// `CTR_EL0.DminLine`, bits [19:16]: log2 of the line size in 4-byte words.
pub fn dcache_line(ctr: u64) -> u32 {
    4u32 << ((ctr >> 16) & 0xf)
}

impl Platform {
    pub fn from_raw(raw: Raw, profile: &Profile) -> Result<Platform, PlatformError> {
        match profile.page_shift {
            14 => {
                if !tgran16_supported(raw.id_aa64mmfr0_el1) {
                    return Err(PlatformError::Granule16Absent);
                }
            }
            _ => return Err(PlatformError::GranuleUnsupported),
        }
        // CNTFRQ_EL0 holds the frequency in its low 32 bits; the rest is RES0.
        let hz = raw.cntfrq_el0 & 0xffff_ffff;
        if hz == 0 {
            return Err(PlatformError::NoCounterFrequency);
        }
        if raw.ncpu == 0 || raw.memsize == 0 {
            return Err(PlatformError::Empty);
        }
        Ok(Platform {
            page_shift: profile.page_shift,
            ncpu: raw.ncpu,
            memsize: raw.memsize,
            dcache_line: dcache_line(raw.ctr_el0),
            counter_hz: hz,
        })
    }
    pub fn page_size(&self) -> u64 {
        1 << self.page_shift
    }
}
