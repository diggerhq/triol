//! Tirol B08: FP/SIMD for EL0 user code.
//!
//! The kernel is built for `aarch64-unknown-none-softfloat`, so kernel Rust never
//! touches V registers, FPCR or FPSR. User code compiled for arm64 does, so the
//! kernel must (1) let EL0 use FP/SIMD (`CPACR_EL1.FPEN = 0b11`) and (2) keep a
//! task's FP/SIMD file intact across every trap, even when the trap path itself
//! uses FP/SIMD or (F03) another thread runs meanwhile.
//!
//! - [`FpState`]: V0..V31, FPCR, FPSR; 528 bytes, same layout as F03's draft.
//! - [`arch`] (aarch64 only): `enable_el0`, `set_fpen`, `save`, `restore`,
//!   `preserve` (save, run the trap handler, restore), `start_task`.
//! - `src/fpsimd.S` is plain assembly that C callers can assemble and link
//!   (`include/tirol_fpsimd.h`).
#![cfg_attr(not(test), no_std)]

#[cfg(target_arch = "aarch64")]
pub mod arch;

/// One task's FP/SIMD register file.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FpState {
    pub v: [u128; 32],
    pub fpcr: u64,
    pub fpsr: u64,
}

pub const OFF_FPCR: usize = 512;
pub const OFF_FPSR: usize = 520;
pub const STATE_SIZE: usize = 528;

// The assembly uses these as literals; keep all three in step.
const _: () = {
    assert!(core::mem::offset_of!(FpState, v) == 0);
    assert!(core::mem::offset_of!(FpState, fpcr) == OFF_FPCR);
    assert!(core::mem::offset_of!(FpState, fpsr) == OFF_FPSR);
    assert!(core::mem::size_of::<FpState>() == STATE_SIZE);
    assert!(core::mem::align_of::<FpState>() == 16);
};

impl FpState {
    /// What a new task starts with: all V registers zero, FPCR 0 (round to
    /// nearest, no flush-to-zero, default NaN off), FPSR 0 (no flags).
    pub const INITIAL: FpState = FpState {
        v: [0; 32],
        fpcr: 0,
        fpsr: 0,
    };

    /// First register that differs from `other`, for register-preservation tests.
    pub fn first_diff(&self, other: &FpState) -> Option<Reg> {
        (0..32)
            .find(|&n| self.v[n] != other.v[n])
            .map(|n| Reg::V(n as u8))
            .or(if self.fpcr != other.fpcr {
                Some(Reg::Fpcr)
            } else if self.fpsr != other.fpsr {
                Some(Reg::Fpsr)
            } else {
                None
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reg {
    V(u8),
    Fpcr,
    Fpsr,
}

impl core::fmt::Display for Reg {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Reg::V(n) => write!(f, "v{n}"),
            Reg::Fpcr => f.write_str("fpcr"),
            Reg::Fpsr => f.write_str("fpsr"),
        }
    }
}

/// CPACR_EL1.FPEN (bits 21:20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Fpen {
    /// 0b00 (and 0b10): FP/SIMD traps at EL0 and EL1.
    TrapAll = 0,
    /// 0b01: EL0 traps (ESR EC 0x07), EL1 does not.
    El1Only = 1,
    /// 0b11: no trap. What user tasks need.
    None = 3,
}

pub const CPACR_FPEN_SHIFT: u32 = 20;
pub const CPACR_FPEN_MASK: u64 = 3 << CPACR_FPEN_SHIFT;

impl Fpen {
    pub fn from_cpacr(cpacr: u64) -> Fpen {
        match (cpacr & CPACR_FPEN_MASK) >> CPACR_FPEN_SHIFT {
            1 => Fpen::El1Only,
            3 => Fpen::None,
            _ => Fpen::TrapAll,
        }
    }

    /// `cpacr` with FPEN replaced and every other bit kept.
    pub fn apply(self, cpacr: u64) -> u64 {
        (cpacr & !CPACR_FPEN_MASK) | ((self as u64) << CPACR_FPEN_SHIFT)
    }

    pub fn el0_allowed(self) -> bool {
        self == Fpen::None
    }
}

/// Distinct, non-trivial register contents for preservation tests: every byte
/// of every register differs from its neighbours and from the other pattern.
pub fn pattern(seed: u8) -> FpState {
    let mut s = FpState::INITIAL;
    for (n, v) in s.v.iter_mut().enumerate() {
        let n = n as u128;
        let hi = 0xf00d_0000_0000_0000u128 | (u128::from(seed) << 40) | (n << 32) | 0x5a5a_a5a5;
        let lo = 0x0123_4567_89ab_0000u128 | (u128::from(seed) << 8) | n;
        *v = (hi << 64) | lo;
    }
    // FPCR: AHP, DN, FZ, RMode=RZ (all writable on -cpu max); FPSR: QC, IDC, IXC..IOC.
    s.fpcr = 0x07c0_0000;
    s.fpsr = 0x0800_009f;
    if seed & 1 == 1 {
        s.fpcr = 0x0040_0000; // RMode = RP only
        s.fpsr = 0x0000_0011; // IXC, IOC
    }
    s
}

#[cfg(test)]
mod tests;
