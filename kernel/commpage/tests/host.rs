//! Host tests. RAM and the table-frame pool are host doubles; tables are B01's real editor
//! and walker, and W^X is B01's alias checker.
use std::cell::Cell;
use std::collections::HashMap;

use tirol_commpage::caps::{self, bits, Feat, IdRegs};
use tirol_commpage::entropy::{self, Absent, Source};
use tirol_commpage::layout::{self as l, Field};
use tirol_commpage::map::{self, Frames};
use tirol_commpage::page::{self, BuildError, Facts, TimeInit};
use tirol_commpage::sysctl::{self, Ctx, Value};
use tirol_commpage::time::{self, Commpage, Counter};
use tirol_commpage::{errno::*, Fail};
use tirol_memory::{Asid, Error, FrameSource, Granule, Result};
use tirol_mmu::alias;
use tirol_mmu::desc::{self, Prot, KOFF};
use tirol_mmu::table::{self, Memory};

const PAGE: u64 = 16384;

#[derive(Default)]
struct Ram(HashMap<u64, u8>);
impl Memory for Ram {
    fn load(&self, pa: u64) -> u64 {
        let mut b = [0u8; 8];
        self.read(pa, &mut b).unwrap();
        u64::from_le_bytes(b)
    }
    fn store(&mut self, pa: u64, v: u64) {
        self.write(pa, &v.to_le_bytes()).unwrap();
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = *self.0.get(&(pa + i as u64)).unwrap_or(&0);
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, d: &[u8]) -> Result<()> {
        for (i, b) in d.iter().enumerate() {
            self.0.insert(pa + i as u64, *b);
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        for a in pa..pa + len {
            self.0.remove(&a);
        }
        Ok(())
    }
}

/// Bump pool that can be told to fail at the n-th allocation; counts live frames.
struct Pool {
    next: u64,
    live: u32,
    fail_at: Option<u32>,
    n: u32,
}
impl Pool {
    fn new(base: u64) -> Self {
        Pool {
            next: base,
            live: 0,
            fail_at: None,
            n: 0,
        }
    }
}
impl FrameSource for Pool {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> Result<u64> {
        self.n += 1;
        if Some(self.n) == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        self.next += PAGE;
        self.live += 1;
        Ok(self.next - PAGE)
    }
    fn free(&mut self, _: Asid, _: u64) -> Result<()> {
        self.live -= 1;
        Ok(())
    }
    fn claim_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
}

/// ID registers QEMU 10 `-cpu max` reports (from the guest transcript in evidence/).
const MAX: IdRegs = IdRegs {
    isar0: 0x1221_f1d2_1221_2120,
    isar1: 0x0011_1111_0221_1052 | (1 << 44),
    pfr0: 0x1101_1111_0011_0011,
    mmfr2: 0x0000_0000_1000_0000 | (1 << 32),
};

fn facts() -> Facts {
    Facts {
        id: MAX,
        mmfr0: 0x0100_0000_0020_1125 | (1 << 20),
        ctr: 4 << 16,
        ncpu: 2,
        memsize: 512 << 20,
    }
}

fn pages() -> page::Pages {
    page::build(
        &facts(),
        &TimeInit {
            timebase_offset: 5,
            cont_timebase: 0,
            boottime_usec: 7,
        },
    )
    .unwrap()
}

#[test]
fn fields_fit_and_do_not_overlap() {
    for set in [l::RW_FIELDS, l::RO_FIELDS] {
        for (i, a) in set.iter().enumerate() {
            assert!(a.off + a.size <= l::AREA, "{}", a.name);
            for b in &set[i + 1..] {
                let ov = a.off < b.off + b.size && b.off < a.off + a.size;
                assert!(!ov, "{} overlaps {}", a.name, b.name);
            }
        }
    }
    // NCPUS is byte 2 of the 32-bit capability word by design.
    assert_eq!(l::NCPUS.off, l::CPU_CAPABILITIES.off + 2);
    const _: () = assert!(l::RW_BASE % PAGE == 0 && l::RO_BASE % PAGE == 0);
    assert!(map::in_nest(l::RW_BASE, 1) && map::in_nest(l::RO_BASE, 1));
    assert!(!map::in_nest(l::NEST_START - PAGE, PAGE));
}

#[test]
fn page_contents() {
    let p = pages();
    assert_eq!(&p.rw[..16], l::SIGNATURE);
    assert_eq!(page::get(&p.rw, l::VERSION), 3);
    let caps = page::get(&p.rw, l::CPU_CAPABILITIES64);
    assert_eq!(page::get(&p.rw, l::CPU_CAPABILITIES), caps & 0xffff_ffff);
    assert_eq!(page::get(&p.rw, l::NCPUS), 2);
    assert_eq!((caps & bits::NCPU_MASK) >> bits::NCPU_SHIFT, 2);
    assert_eq!(caps & bits::UP, 0);
    assert_eq!(caps & bits::CACHE64, bits::CACHE64);
    for f in [l::ACTIVE_CPUS, l::PHYSICAL_CPUS, l::LOGICAL_CPUS] {
        assert_eq!(page::get(&p.rw, f), 2, "{}", f.name);
    }
    assert_eq!(page::get(&p.rw, l::MEMORY_SIZE), 512 << 20);
    assert_eq!(page::get(&p.rw, l::CACHE_LINESIZE), 64);
    assert_eq!(page::get(&p.rw, l::USER_TIMEBASE), 1);
    assert_eq!(page::get(&p.rw, l::TIMEBASE_OFFSET), 5);
    assert_eq!(page::get(&p.rw, l::BOOTTIME_USEC), 7);
    assert_eq!(page::get(&p.rw, l::CPUFAMILY), 0);
    for f in [
        l::RO_USER_PAGE_SHIFT_64,
        l::RO_USER_PAGE_SHIFT_32,
        l::RO_KERNEL_PAGE_SHIFT,
    ] {
        assert_eq!(page::get(&p.ro, f), 14);
    }
    assert_eq!(page::get(&p.rw, l::USER_PAGE_SHIFT_64_LEGACY), 14);
}

#[test]
fn build_refuses_bad_facts() {
    let mut f = facts();
    f.mmfr0 &= !(0xf << 20);
    assert_eq!(
        page::build(&f, &TimeInit::default()),
        Err(BuildError::Granule16Absent)
    );
    let mut f = facts();
    f.ncpu = 0;
    assert_eq!(
        page::build(&f, &TimeInit::default()),
        Err(BuildError::BadCounts)
    );
    f.ncpu = 256;
    assert_eq!(
        page::build(&f, &TimeInit::default()),
        Err(BuildError::BadCounts)
    );
}

#[test]
fn caps_follow_registers() {
    let c = caps::capabilities(&MAX, 1, 64);
    for b in [
        bits::LSE,
        bits::CRC32,
        bits::CRYPTO,
        bits::SHA512,
        bits::SHA3,
        bits::FP16,
        bits::UP,
        bits::ADV_SIMD,
        bits::VFP,
        bits::JSCVT,
        bits::FCMA,
        bits::LRCPC2,
        bits::DOTPROD,
    ] {
        assert_eq!(c & b, b, "{b:#x}");
    }
    // A CPU with no optional instructions and no FP/SIMD.
    let bare = IdRegs {
        pfr0: 0xff << 16,
        ..IdRegs::default()
    };
    let c = caps::capabilities(&bare, 4, 32);
    assert_eq!(c, bits::EVENT | bits::CACHE32 | (4 << bits::NCPU_SHIFT));
    assert!(!bare.has(Feat::Rng) && MAX.has(Feat::Rng));
    // Crypto needs all four of AES, PMULL, SHA1, SHA256.
    let no_pmull = IdRegs {
        isar0: MAX.isar0 & !(0xf << 4) | (1 << 4),
        ..MAX
    };
    assert_eq!(caps::capabilities(&no_pmull, 1, 64) & bits::CRYPTO, 0);
}

#[test]
fn map_user_read_only_and_wx_clean() {
    let mut m = Ram::default();
    let mut pool = Pool::new(0x4900_0000);
    let root = table::new_table(&mut m, &mut pool, 1).unwrap();
    let kroot = table::new_table(&mut m, &mut pool, 0).unwrap();
    let f = Frames {
        rw: 0x4800_0000,
        ro: 0x4800_4000,
    };
    let p = pages();
    m.write(f.rw, &p.rw).unwrap();
    m.write(f.ro, &p.ro).unwrap();
    // Kernel linear aliases of both frames stay RW (never executable).
    for pa in [f.rw, f.ro] {
        let mut c = table::Created::default();
        table::ensure(&mut m, &mut pool, 0, kroot, pa + KOFF, &mut c).unwrap();
        table::install(
            &mut m,
            kroot,
            pa + KOFF,
            desc::page(pa, Prot::K_RW, true).unwrap(),
        )
        .unwrap();
    }
    let before = pool.live;
    map::map(&mut m, &mut pool, 1, root, f).unwrap();
    assert_eq!(pool.live, before + 2, "one L2 and one L3 table");
    assert_eq!(
        map::lookup(&m, root, l::RW_BASE + 0x22),
        Some((f.rw + 0x22, "u-r"))
    );
    assert_eq!(
        map::lookup(&m, root, l::RO_BASE + 0x25),
        Some((f.ro + 0x25, "u-r"))
    );
    assert_eq!(map::lookup(&m, root, l::RW_BASE + PAGE), None);
    let st = alias::check(&m, kroot, &[root]).unwrap();
    assert_eq!(st.user_pages, 2);
    // Read through the walk, as a program would.
    let (pa, _) = map::lookup(&m, root, l::RW_BASE).unwrap();
    let mut sig = [0u8; 16];
    m.read(pa, &mut sig).unwrap();
    assert_eq!(&sig, l::SIGNATURE);
}

#[test]
fn map_failure_leaves_nothing_linked() {
    for fail in 1..=2 {
        let mut m = Ram::default();
        let mut pool = Pool::new(0x4900_0000);
        let root = table::new_table(&mut m, &mut pool, 1).unwrap();
        pool.n = 0;
        pool.fail_at = Some(fail);
        let live = pool.live;
        let r = map::map(
            &mut m,
            &mut pool,
            1,
            root,
            Frames {
                rw: 0x4800_0000,
                ro: 0x4800_4000,
            },
        );
        assert_eq!(r.err(), Some(Error::OutOfMemory));
        assert_eq!(pool.live, live, "fail at {fail}: tables leaked");
        assert_eq!(map::lookup(&m, root, l::RW_BASE), None);
        assert_eq!(map::lookup(&m, root, l::RO_BASE), None);
        for i in 0..2048u64 {
            assert_eq!(m.load(root + 8 * i), 0, "root slot {i} linked");
        }
    }
}

struct Bytes<'a> {
    p: &'a [u8],
    /// Changes TIMEBASE_OFFSET / CONT_TIMEBASE on the n-th read (simulates a kernel update).
    flip: Cell<u32>,
}
impl Commpage for Bytes<'_> {
    fn u8_at(&self, off: usize) -> u8 {
        self.p[off]
    }
    fn u64_at(&self, off: usize) -> u64 {
        let v = u64::from_le_bytes(self.p[off..off + 8].try_into().unwrap());
        let n = self.flip.get();
        if n > 0 {
            self.flip.set(n - 1);
            if n == 1 {
                return v + 1000;
            }
        }
        v
    }
}

struct Steps(u64, u64);
impl Counter for Steps {
    fn ticks(&mut self) -> u64 {
        self.0 += self.1;
        self.0
    }
}

#[test]
fn absolute_and_continuous_time() {
    let p = pages();
    let cp = Bytes {
        p: &p.rw,
        flip: Cell::new(0),
    };
    let mut c = Steps(100, 3);
    assert_eq!(time::mach_absolute_time(&cp, &mut c), Ok(108));
    // An offset change between the two reads forces a retry.
    let cp2 = Bytes {
        p: &p.rw,
        flip: Cell::new(2),
    };
    let mut c2 = Steps(100, 3);
    assert_eq!(time::mach_absolute_time(&cp2, &mut c2), Ok(111));
    let mut rw = p.rw;
    page::set_cont_timebase(&mut rw, 40);
    let cp3 = Bytes {
        p: &rw,
        flip: Cell::new(0),
    };
    assert_eq!(
        time::mach_continuous_time(&cp3, &mut Steps(0, 1)),
        Ok(1 + 5 + 40)
    );
    // Hardware path.
    rw[l::CONT_HWCLOCK.off] = 1;
    rw[l::CONT_HW_TIMEBASE.off] = 9;
    let cp4 = Bytes {
        p: &rw,
        flip: Cell::new(0),
    };
    assert_eq!(time::mach_continuous_time(&cp4, &mut Steps(0, 1)), Ok(10));
    // No user timebase: the trap path is not provided here, and says so.
    rw[l::USER_TIMEBASE.off] = 0;
    let cp5 = Bytes {
        p: &rw,
        flip: Cell::new(0),
    };
    assert_eq!(
        time::mach_absolute_time(&cp5, &mut Steps(0, 1))
            .unwrap_err()
            .unsupported(),
        Some("mach_absolute_time_trap")
    );
}

#[test]
fn monotonic_run_counts_and_never_clamps() {
    let p = pages();
    let cp = Bytes {
        p: &p.rw,
        flip: Cell::new(0),
    };
    let mut c = Steps(0, 1);
    let r = time::monotonic(1_000_000, || time::mach_absolute_time(&cp, &mut c)).unwrap();
    assert_eq!((r.reads, r.backwards, r.repeats), (1_000_000, 0, 0));
    assert_eq!(r.last - r.first, 999_999);
    // Negative: a counter that steps back once is counted.
    let mut seq = [5u64, 6, 7, 3, 8, 8].into_iter();
    let r = time::monotonic(6, || Ok(seq.next().unwrap())).unwrap();
    assert_eq!((r.backwards, r.repeats, r.last), (1, 1, 8));
}

#[test]
fn timebase_is_reduced() {
    assert_eq!(
        time::timebase(62_500_000).unwrap(),
        time::Timebase {
            numer: 16,
            denom: 1
        }
    );
    assert_eq!(
        time::timebase(24_000_000).unwrap(),
        time::Timebase {
            numer: 125,
            denom: 3
        }
    );
    assert_eq!(
        time::timebase(1_000_000_000).unwrap(),
        time::Timebase { numer: 1, denom: 1 }
    );
    assert!(time::timebase(0).is_err());
}

struct Seq(u64, u32);
impl Source for Seq {
    fn next(&mut self) -> Option<u64> {
        if self.1 > 0 {
            self.1 -= 1;
            return None;
        }
        self.0 += 0x0101_0101_0101_0101;
        Some(self.0)
    }
}

#[test]
fn getentropy_rules() {
    let mut got = Vec::new();
    entropy::getentropy(&mut Seq(0, 3), true, 13, |b| {
        got = b.to_vec();
        Ok(())
    })
    .unwrap();
    assert_eq!(got.len(), 13);
    assert_eq!(&got[..8], &[1; 8]);
    assert_eq!(&got[8..], &[2; 5]);
    let none = |_: &[u8]| -> std::result::Result<(), ()> { panic!("no copy expected") };
    assert_eq!(
        entropy::getentropy(&mut Seq(0, 0), true, 257, none),
        Err(Fail::Errno(EINVAL))
    );
    assert!(entropy::getentropy(&mut Seq(0, 0), true, 256, |b| {
        assert_eq!(b.len(), 256);
        Ok(())
    })
    .is_ok());
    assert_eq!(
        entropy::getentropy(&mut Absent, false, 8, none)
            .unwrap_err()
            .unsupported(),
        Some("entropy_source")
    );
    // A present source that keeps failing is an error, never zeros.
    assert_eq!(
        entropy::getentropy(&mut Seq(0, 1000), true, 8, none).unwrap_err(),
        Fail::Unsupported {
            what: "entropy_source_failed",
            errno: EIO
        }
    );
    assert_eq!(
        entropy::getentropy(&mut Seq(0, 0), true, 8, |_| Err(())),
        Err(Fail::Errno(EFAULT))
    );
    assert!(entropy::getentropy(&mut Seq(0, 0), true, 0, |b| {
        assert!(b.is_empty());
        Ok(())
    })
    .is_ok());
}

#[test]
fn sysctl_types_and_delegation() {
    let ctx = Ctx {
        id: MAX,
        usrstack: 0x1_6FE0_0000,
        boottime_usec: 1_700_000_000_250_000,
    };
    let base = tirol_vmapi::platform::Platform {
        page_shift: 14,
        dcache_line: 64,
        ncpu: 2,
        memsize: 512 << 20,
        counter_hz: 62_500_000,
    };
    let get = |n: &str| sysctl::by_name(n, &ctx, &base);
    assert_eq!(get("hw.optional.arm64"), Ok(Value::Int(1)));
    assert_eq!(get("hw.optional.arm.FEAT_LSE"), Ok(Value::Int(1)));
    assert_eq!(get("hw.optional.armv8_1_atomics"), Ok(Value::Int(1)));
    assert_eq!(get("hw.optional.neon"), Ok(Value::Int(1)));
    assert_eq!(get("kern.usrstack64"), Ok(Value::Quad(0x1_6FE0_0000)));
    assert_eq!(
        get("kern.boottime"),
        Ok(Value::Timeval {
            sec: 1_700_000_000,
            usec: 250_000
        })
    );
    assert_eq!(get("kern.boottime").unwrap().size(), 16);
    // Delegated to F02's table.
    assert_eq!(get("hw.ncpu"), Ok(Value::Int(2)));
    assert_eq!(get("hw.pagesize"), Ok(Value::Quad(16384)));
    // Unknown names, unknown FEAT leaves and identity are explicit.
    for n in [
        "hw.optional.arm.FEAT_NOPE",
        "kern.nope",
        "kern.osproductversion",
        "hw.optional.arm.caps",
    ] {
        match get(n) {
            Err(Fail::Unsupported { errno, .. }) => assert_eq!(errno, ENOENT, "{n}"),
            r => panic!("{n}: {r:?}"),
        }
    }
    // A CPU without LSE answers 0, not 1.
    let bare = Ctx {
        id: IdRegs::default(),
        ..ctx
    };
    assert_eq!(
        sysctl::by_name("hw.optional.arm.FEAT_LSE", &bare, &base),
        Ok(Value::Int(0))
    );
    let nort = Ctx {
        boottime_usec: 0,
        ..ctx
    };
    assert!(sysctl::by_name("kern.boottime", &nort, &base).is_err());
    let mut n = 0;
    sysctl::names(|a, b| {
        n += 1;
        let name = format!("{a}{b}");
        assert!(sysctl::own(&name, &ctx).is_some(), "{name}");
    });
    assert!(n > 40);
}

#[test]
fn field_helper_roundtrip() {
    let mut p = [0u8; l::AREA];
    let f = Field {
        name: "t",
        off: 8,
        size: 2,
    };
    p[8] = 0x34;
    p[9] = 0x12;
    assert_eq!(page::get(&p, f), 0x1234);
}
