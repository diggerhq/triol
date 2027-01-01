//! Sysctl names K10 adds on top of F02's table (`kernel/vmapi/src/sysctl.rs`).
//!
//! K10 owns the CPU-feature names (`hw.optional.*`, derived from the ID registers),
//! `hw.cpu64bit_capable`, `kern.usrstack64` and `kern.boottime`. Every other name goes to the
//! [`Base`] table; [`tirol_vmapi::platform::Platform`] implements it with
//! `tirol_vmapi::sysctl::by_name`. A name neither table knows is explicit unsupported with `ENOENT`.

use crate::caps::{self, Feat, IdRegs};
use crate::errno::ENOENT;
use crate::{Fail, Ret};

/// A value with its Darwin type. `Timeval` is `struct timeval` (16 bytes on arm64).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Int(i32),
    Quad(u64),
    Str(&'static str),
    Timeval { sec: i64, usec: i32 },
}

impl Value {
    /// Darwin type letter as `sysctl -d`/`oidfmt` reports it: I, Q, A, S.
    pub fn kind(&self) -> char {
        match self {
            Value::Int(_) => 'I',
            Value::Quad(_) => 'Q',
            Value::Str(_) => 'A',
            Value::Timeval { .. } => 'S',
        }
    }
    /// Size in bytes of the value as copied out.
    pub fn size(&self) -> usize {
        match self {
            Value::Int(_) => 4,
            Value::Quad(_) => 8,
            Value::Str(s) => s.len() + 1,
            Value::Timeval { .. } => 16,
        }
    }
}

/// The table K10 delegates to (F02's `by_name`).
pub trait Base {
    fn by_name(&self, name: &str) -> Ret<Value>;
}

/// Measured inputs for K10's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ctx {
    pub id: IdRegs,
    /// Top of the main thread's stack (from the loader's layout profile).
    pub usrstack: u64,
    /// Boot time in Unix microseconds; 0 when there was no RTC.
    pub boottime_usec: u64,
}

const LEGACY: &[(&str, Feat)] = &[
    ("hw.optional.floatingpoint", Feat::Fp),
    ("hw.optional.neon", Feat::AdvSimd),
    ("hw.optional.neon_hpfp", Feat::AdvSimd),
    ("hw.optional.neon_fp16", Feat::Fp16),
    ("hw.optional.armv8_crc32", Feat::Crc32),
    ("hw.optional.armv8_1_atomics", Feat::Lse),
    ("hw.optional.armv8_2_fhm", Feat::Fhm),
    ("hw.optional.armv8_2_sha512", Feat::Sha512),
    ("hw.optional.armv8_2_sha3", Feat::Sha3),
    ("hw.optional.armv8_3_compnum", Feat::Fcma),
];

/// Names that would state Apple identity or a format K10 does not build: explicit unsupported.
const NO: &[(&str, &str)] = &[
    ("hw.optional.arm.caps", "sysctl_arm_caps"),
    ("kern.osproductversion", "sysctl_kern_osproductversion"),
    ("kern.osversion", "sysctl_kern_osversion"),
];

const ARM: &str = "hw.optional.arm.";

/// K10's answer for `name`, or `None` when the name belongs to the base table.
pub fn own(name: &str, c: &Ctx) -> Option<Ret<Value>> {
    let flag = |b: bool| Some(Ok(Value::Int(b as i32)));
    if let Some(&(_, what)) = NO.iter().find(|(n, _)| *n == name) {
        return Some(Err(Fail::Unsupported {
            what,
            errno: ENOENT,
        }));
    }
    if let Some(&(_, f)) = LEGACY.iter().find(|(n, _)| *n == name) {
        return flag(c.id.has(f));
    }
    if let Some(leaf) = name.strip_prefix(ARM) {
        let f = caps::ALL.iter().find(|f| f.arm_name() == Some(leaf))?;
        return flag(c.id.has(*f));
    }
    match name {
        "hw.optional.arm64" | "hw.cpu64bit_capable" => flag(true),
        "kern.usrstack64" => Some(Ok(Value::Quad(c.usrstack))),
        "kern.boottime" if c.boottime_usec == 0 => Some(Err(Fail::Unsupported {
            what: "sysctl_kern_boottime",
            errno: ENOENT,
        })),
        "kern.boottime" => Some(Ok(Value::Timeval {
            sec: (c.boottime_usec / 1_000_000) as i64,
            usec: (c.boottime_usec % 1_000_000) as i32,
        })),
        _ => None,
    }
}

/// K10 first, then the base table; unknown names are unsupported with `ENOENT`.
pub fn by_name(name: &str, c: &Ctx, base: &impl Base) -> Ret<Value> {
    own(name, c).unwrap_or_else(|| base.by_name(name))
}

/// Every name K10 answers itself, for listing and the guest transcript.
pub fn names(mut f: impl FnMut(&str, &str)) {
    for n in ["hw.optional.arm64", "hw.cpu64bit_capable"] {
        f(n, "");
    }
    for (n, _) in LEGACY {
        f(n, "");
    }
    for feat in caps::ALL {
        if let Some(leaf) = feat.arm_name() {
            f(ARM, leaf);
        }
    }
    for n in ["kern.usrstack64", "kern.boottime"] {
        f(n, "");
    }
    for (n, _) in NO {
        f(n, "");
    }
}

/// F02's table as the base: `tirol_vmapi::sysctl::by_name` over the guest's measured platform.
impl Base for tirol_vmapi::platform::Platform {
    fn by_name(&self, name: &str) -> Ret<Value> {
        use tirol_vmapi::sysctl::Value as V;
        match tirol_vmapi::sysctl::by_name(name, self) {
            Ok(V::Int(v)) => Ok(Value::Int(v)),
            Ok(V::Quad(v)) => Ok(Value::Quad(v)),
            Ok(V::Str(v)) => Ok(Value::Str(v)),
            Err(tirol_vmapi::Fail::Errno(e)) => Err(Fail::Errno(e)),
            Err(tirol_vmapi::Fail::Unsupported { what, errno }) => {
                Err(Fail::Unsupported { what, errno })
            }
        }
    }
}
