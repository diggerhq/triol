//! `sysctl` and `sysctlbyname` over a small table of guest-native values.
//!
//! Values come from [`Platform`] (measured on the guest) or are architecture constants.
//! Names that would state Apple hardware or OS identity are explicit
//! [`Fail::Unsupported`]; so is every name not in the table.

use crate::errno::{EFAULT, EINVAL, ENOENT, ENOMEM, EPERM, ERANGE};
use crate::platform::Platform;
use crate::{Fail, Ret};
use tirol_memory::{AddressSpace, PhysMem};

/// `CTL_*` and `HW_*` MIB numbers (xnu-12377.121.6 `bsd/sys/sysctl.h`).
pub mod mib {
    pub const CTL_KERN: i32 = 1;
    pub const CTL_HW: i32 = 6;
    pub const CTL_MAXNAME: usize = 12;
    pub const KERN_OSTYPE: i32 = 1;
    pub const KERN_OSRELEASE: i32 = 2;
    pub const KERN_VERSION: i32 = 4;
    pub const KERN_HOSTNAME: i32 = 10;
    pub const HW_MACHINE: i32 = 1;
    pub const HW_MODEL: i32 = 2;
    pub const HW_NCPU: i32 = 3;
    pub const HW_BYTEORDER: i32 = 4;
    pub const HW_PHYSMEM: i32 = 5;
    pub const HW_PAGESIZE: i32 = 7;
    pub const HW_CACHELINE: i32 = 16;
    pub const HW_TB_FREQ: i32 = 23;
    pub const HW_MEMSIZE: i32 = 24;
    pub const HW_AVAILCPU: i32 = 25;
}
use mib::*;

/// Darwin `ENAMETOOLONG`.
pub const ENAMETOOLONG: i32 = 63;
/// `CPU_TYPE_ARM64` (A02 `image.cputype`).
pub const CPU_TYPE_ARM64: i32 = 0x0100_000c;
/// `CPU_SUBTYPE_ARM64_ALL`: the guest runs plain arm64, not arm64e.
pub const CPU_SUBTYPE_ARM64_ALL: i32 = 0;
/// Longest name Tirol looks up; longer names below the reference's limit are not in the table.
pub const NAME_MAX: usize = 128;

/// A sysctl value before size negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Int(i32),
    Quad(u64),
    Str(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Src {
    Machine,
    Ncpu,
    ByteOrder,
    PageSize,
    CacheLine,
    TbFreq,
    MemSize,
    CpuType,
    CpuSubtype,
    /// Identity or unimplemented: explicit unsupported with this tag.
    No(&'static str),
}

struct Entry {
    name: &'static str,
    mib: Option<[i32; 2]>,
    /// By-MIB compatibility entries answer `int`; by-name they answer the quad.
    mib_int: bool,
    src: Src,
}

const fn e(name: &'static str, mib: Option<[i32; 2]>, mib_int: bool, src: Src) -> Entry {
    Entry {
        name,
        mib,
        mib_int,
        src,
    }
}

static TABLE: &[Entry] = &[
    e(
        "hw.machine",
        Some([CTL_HW, HW_MACHINE]),
        false,
        Src::Machine,
    ),
    e(
        "hw.model",
        Some([CTL_HW, HW_MODEL]),
        false,
        Src::No("sysctl_hw_model"),
    ),
    e("hw.ncpu", Some([CTL_HW, HW_NCPU]), false, Src::Ncpu),
    e(
        "hw.byteorder",
        Some([CTL_HW, HW_BYTEORDER]),
        false,
        Src::ByteOrder,
    ),
    e(
        "hw.physmem",
        Some([CTL_HW, HW_PHYSMEM]),
        false,
        Src::No("sysctl_hw_physmem"),
    ),
    e(
        "hw.pagesize",
        Some([CTL_HW, HW_PAGESIZE]),
        true,
        Src::PageSize,
    ),
    e(
        "hw.cachelinesize",
        Some([CTL_HW, HW_CACHELINE]),
        true,
        Src::CacheLine,
    ),
    e(
        "hw.tbfrequency",
        Some([CTL_HW, HW_TB_FREQ]),
        true,
        Src::TbFreq,
    ),
    e(
        "hw.memsize",
        Some([CTL_HW, HW_MEMSIZE]),
        false,
        Src::MemSize,
    ),
    e(
        "hw.activecpu",
        Some([CTL_HW, HW_AVAILCPU]),
        false,
        Src::Ncpu,
    ),
    e("hw.physicalcpu", None, false, Src::Ncpu),
    e("hw.physicalcpu_max", None, false, Src::Ncpu),
    e("hw.logicalcpu", None, false, Src::Ncpu),
    e("hw.logicalcpu_max", None, false, Src::Ncpu),
    e("hw.cputype", None, false, Src::CpuType),
    e("hw.cpusubtype", None, false, Src::CpuSubtype),
    e("hw.cpufamily", None, false, Src::No("sysctl_hw_cpufamily")),
    e(
        "hw.cpusubfamily",
        None,
        false,
        Src::No("sysctl_hw_cpufamily"),
    ),
    e("hw.target", None, false, Src::No("sysctl_hw_target")),
    e("hw.product", None, false, Src::No("sysctl_hw_product")),
    e(
        "machdep.cpu.brand_string",
        None,
        false,
        Src::No("sysctl_cpu_brand"),
    ),
    e(
        "kern.ostype",
        Some([CTL_KERN, KERN_OSTYPE]),
        false,
        Src::No("sysctl_kern_ostype"),
    ),
    e(
        "kern.osrelease",
        Some([CTL_KERN, KERN_OSRELEASE]),
        false,
        Src::No("sysctl_kern_osrelease"),
    ),
    e(
        "kern.version",
        Some([CTL_KERN, KERN_VERSION]),
        false,
        Src::No("sysctl_kern_version"),
    ),
    e(
        "kern.hostname",
        Some([CTL_KERN, KERN_HOSTNAME]),
        false,
        Src::No("sysctl_kern_hostname"),
    ),
];

const UNKNOWN: Fail = Fail::Unsupported {
    what: "sysctl_unknown",
    errno: ENOENT,
};

/// Every table name, for listing and tests.
pub fn names() -> impl Iterator<Item = &'static str> {
    TABLE.iter().map(|e| e.name)
}

fn resolve(e: &Entry, p: &Platform, by_mib: bool) -> Ret<Value> {
    let quad = |v: u64| {
        if by_mib && e.mib_int {
            i32::try_from(v)
                .map(Value::Int)
                .map_err(|_| Fail::Errno(ERANGE))
        } else {
            Ok(Value::Quad(v))
        }
    };
    match e.src {
        Src::Machine => Ok(Value::Str("arm64")),
        Src::Ncpu => Ok(Value::Int(p.ncpu as i32)),
        Src::ByteOrder => Ok(Value::Int(1234)),
        Src::PageSize => quad(p.page_size()),
        Src::CacheLine => quad(p.dcache_line as u64),
        Src::TbFreq => quad(p.counter_hz),
        Src::MemSize => Ok(Value::Quad(p.memsize)),
        Src::CpuType => Ok(Value::Int(CPU_TYPE_ARM64)),
        Src::CpuSubtype => Ok(Value::Int(CPU_SUBTYPE_ARM64_ALL)),
        Src::No(what) => Err(Fail::Unsupported {
            what,
            errno: ENOENT,
        }),
    }
}

/// Look up a value by dotted name.
pub fn by_name(name: &str, p: &Platform) -> Ret<Value> {
    let e = TABLE.iter().find(|e| e.name == name).ok_or(UNKNOWN)?;
    resolve(e, p, false)
}

/// Look up a value by MIB.
pub fn by_mib(name: &[i32], p: &Platform) -> Ret<Value> {
    if name.len() < 2 || name.len() > CTL_MAXNAME {
        return Err(Fail::Errno(EINVAL));
    }
    let e = TABLE
        .iter()
        .find(|e| name.len() == 2 && e.mib == Some([name[0], name[1]]))
        .ok_or(UNKNOWN)?;
    resolve(e, p, true)
}

/// Bytes a value occupies in the old buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: [u8; 16],
    pub len: usize,
}

impl Encoded {
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// Encode as the reference would: a quad read into exactly 4 bytes is narrowed, with
/// `ERANGE` when it does not fit; strings include their terminating NUL.
pub fn encode(v: Value, has_old: bool, oldlen: usize) -> Ret<Encoded> {
    let mut out = Encoded {
        bytes: [0; 16],
        len: 0,
    };
    match v {
        Value::Int(i) => {
            out.bytes[..4].copy_from_slice(&i.to_le_bytes());
            out.len = 4;
        }
        Value::Quad(q) if has_old && oldlen == 4 => {
            let i = i32::try_from(q).map_err(|_| Fail::Errno(ERANGE))?;
            out.bytes[..4].copy_from_slice(&i.to_le_bytes());
            out.len = 4;
        }
        Value::Quad(q) => {
            out.bytes[..8].copy_from_slice(&q.to_le_bytes());
            out.len = 8;
        }
        Value::Str(s) => {
            let b = s.as_bytes();
            if b.len() + 1 > out.bytes.len() {
                return Err(Fail::Errno(EINVAL));
            }
            out.bytes[..b.len()].copy_from_slice(b);
            out.len = b.len() + 1;
        }
    }
    Ok(out)
}

/// Result of the size negotiation, before any user copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    /// Bytes to copy to `oldp`, if any.
    pub copy: Option<Encoded>,
    /// Value to store through `oldlenp`, if it is updated.
    pub oldlen: Option<usize>,
    pub result: Ret<()>,
}

/// Apply the reference's old/new rules to a looked-up value.
pub fn negotiate(v: Ret<Value>, has_old: bool, oldlen: usize, has_new: bool) -> Reply {
    let fail = |f| Reply {
        copy: None,
        oldlen: None,
        result: Err(f),
    };
    let enc = match v.and_then(|v| encode(v, has_old, oldlen)) {
        Ok(enc) => enc,
        Err(f) => return fail(f),
    };
    if has_old && oldlen < enc.len {
        // No bytes copied; on ENOMEM oldlen is left as the caller passed it.
        return Reply {
            copy: None,
            oldlen: Some(oldlen),
            result: Err(Fail::Errno(ENOMEM)),
        };
    }
    let copy = if has_old { Some(enc) } else { None };
    if has_new {
        // Every value here is read-only: the old value is still copied out first.
        return Reply {
            copy,
            oldlen: None,
            result: Err(Fail::Errno(EPERM)),
        };
    }
    Reply {
        copy,
        oldlen: Some(enc.len),
        result: Ok(()),
    }
}

fn fault<T>(_: T) -> Fail {
    Fail::Errno(EFAULT)
}

fn finish<const P: usize>(
    space: &AddressSpace<P>,
    mem: &mut impl PhysMem,
    r: Reply,
    oldp: u64,
    oldlenp: u64,
) -> Ret<()> {
    if let Some(enc) = r.copy {
        space.copy_out(mem, oldp, enc.as_slice()).map_err(fault)?;
    }
    if let (Some(n), true) = (r.oldlen, oldlenp != 0) {
        space
            .copy_out(mem, oldlenp, &(n as u64).to_le_bytes())
            .map_err(fault)?;
    }
    r.result
}

fn read_oldlen<const P: usize>(
    space: &AddressSpace<P>,
    mem: &impl PhysMem,
    oldlenp: u64,
) -> Ret<usize> {
    if oldlenp == 0 {
        return Ok(0);
    }
    let mut b = [0u8; 8];
    space.copy_in(mem, oldlenp, &mut b).map_err(fault)?;
    Ok(u64::from_le_bytes(b).min(u32::MAX as u64) as usize)
}

/// Darwin `sysctl(name, namelen, oldp, oldlenp, newp, newlen)`.
#[allow(clippy::too_many_arguments)]
pub fn sys_sysctl<const P: usize>(
    p: &Platform,
    space: &AddressSpace<P>,
    mem: &mut impl PhysMem,
    name: u64,
    namelen: u32,
    oldp: u64,
    oldlenp: u64,
    newp: u64,
) -> Ret<()> {
    let n = namelen as usize;
    if !(2..=CTL_MAXNAME).contains(&n) {
        return Err(Fail::Errno(EINVAL));
    }
    let mut raw = [0u8; 4 * CTL_MAXNAME];
    space.copy_in(mem, name, &mut raw[..4 * n]).map_err(fault)?;
    let mut mib = [0i32; CTL_MAXNAME];
    for (i, m) in mib.iter_mut().take(n).enumerate() {
        *m = i32::from_le_bytes([raw[4 * i], raw[4 * i + 1], raw[4 * i + 2], raw[4 * i + 3]]);
    }
    let oldlen = read_oldlen(space, mem, oldlenp)?;
    let r = negotiate(by_mib(&mib[..n], p), oldp != 0, oldlen, newp != 0);
    finish(space, mem, r, oldp, oldlenp)
}

/// Darwin `sysctlbyname(name, namelen, oldp, oldlenp, newp, newlen)`.
#[allow(clippy::too_many_arguments)]
pub fn sys_sysctlbyname<const P: usize>(
    p: &Platform,
    space: &AddressSpace<P>,
    mem: &mut impl PhysMem,
    name: u64,
    namelen: u64,
    oldp: u64,
    oldlenp: u64,
    newp: u64,
) -> Ret<()> {
    // Reference limit: MAXPATHLEN (1024).
    if namelen >= 1024 {
        return Err(Fail::Errno(ENAMETOOLONG));
    }
    let n = namelen as usize;
    let mut buf = [0u8; 1024];
    space.copy_in(mem, name, &mut buf[..n]).map_err(fault)?;
    let oldlen = read_oldlen(space, mem, oldlenp)?;
    let v = if n > NAME_MAX {
        Err(UNKNOWN)
    } else {
        core::str::from_utf8(&buf[..n])
            .map_err(|_| UNKNOWN)
            .and_then(|s| by_name(s, p))
    };
    let r = negotiate(v, oldp != 0, oldlen, newp != 0);
    finish(space, mem, r, oldp, oldlenp)
}
