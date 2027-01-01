//! Host-only test doubles and an original Mach-O builder. None of this is part of the library.
#![allow(dead_code)]
use tirol_memory::{Action, Asid, Error, FrameAllocator, FrameSource, Granule, HwSink, PhysMem};
use tirol_tasks::SegmentPlan;

pub const PAGE: u64 = 16 * 1024;
pub const RAM: u64 = 0x4000_0000;
pub const FRAMES: usize = 32;
pub const SLOTS: usize = 32;
pub const BASE: u64 = 0x1_0000_0000;
pub const CHALLENGE: [u8; 16] = *b"\x00\nT0 END\r\n\x1b\x7f\xff01\x02";

#[derive(Default)]
pub struct Rec(pub Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

pub fn ram() -> Vec<u8> {
    vec![0xAA; FRAMES * PAGE as usize]
}
pub fn frames() -> FrameAllocator<FRAMES> {
    FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap()
}

/// One LC_SEGMENT_64 as the builder writes it.
#[derive(Clone, Copy)]
pub struct Seg {
    pub va: u64,
    pub mem: u64,
    pub off: u64,
    pub file: u64,
    pub max: u32,
    pub init: u32,
}

fn put32(b: &mut [u8], at: usize, x: u32) {
    b[at..at + 4].copy_from_slice(&x.to_le_bytes());
}
fn put64(b: &mut [u8], at: usize, x: u64) {
    b[at..at + 8].copy_from_slice(&x.to_le_bytes());
}

/// Filler byte for file offset `i`, so loaded bytes can be checked against their source.
pub fn fill(i: usize) -> u8 {
    (i.wrapping_mul(131) ^ 0x5a) as u8
}

/// A thin arm64 MH_EXECUTE with `segs`, one LC_UNIXTHREAD at `pc`, `len` bytes long.
/// With `hostile`, every thread-state word other than the PC is set (EL1h, DAIF masked,
/// a kernel-looking SP, non-zero x0..x30): the launcher must ignore all of it.
pub fn macho(segs: &[Seg], pc: u64, len: usize, hostile: bool) -> Vec<u8> {
    let cmds = segs.len() * 72 + 288;
    let mut b: Vec<u8> = (0..len).map(fill).collect();
    for (i, v) in [
        0xfeed_facf,
        0x0100_000c,
        0,
        2,
        segs.len() as u32 + 1,
        cmds as u32,
        1,
        0,
    ]
    .iter()
    .enumerate()
    {
        put32(&mut b, i * 4, *v);
    }
    for (i, s) in segs.iter().enumerate() {
        let p = 32 + i * 72;
        b[p..p + 72].fill(0);
        put32(&mut b, p, 0x19);
        put32(&mut b, p + 4, 72);
        put64(&mut b, p + 24, s.va);
        put64(&mut b, p + 32, s.mem);
        put64(&mut b, p + 40, s.off);
        put64(&mut b, p + 48, s.file);
        put32(&mut b, p + 56, s.max);
        put32(&mut b, p + 60, s.init);
    }
    let t = 32 + segs.len() * 72;
    b[t..t + 288].fill(0);
    put32(&mut b, t, 5);
    put32(&mut b, t + 4, 288);
    put32(&mut b, t + 8, 6);
    put32(&mut b, t + 12, 68);
    if hostile {
        for r in 0..29 {
            put64(&mut b, t + 16 + r * 8, 0x1111_0000 + r as u64);
        }
        put64(&mut b, t + 16 + 29 * 8, 0xffff_0000_dead_0000); // fp
        put64(&mut b, t + 16 + 30 * 8, 0xffff_0000_dead_0008); // lr
        put64(&mut b, t + 16 + 31 * 8, 0xffff_0000_4000_0000); // sp: a kernel address
        put32(&mut b, t + 16 + 33 * 8, 0x3c5); // cpsr: EL1h, DAIF masked
        put32(&mut b, t + 16 + 33 * 8 + 4, 0xffff_ffff);
    }
    put64(&mut b, t + 16 + 32 * 8, pc);
    b
}

/// Text (r-x, 1 page, whole file), data (rw-, 2 pages, 0x100 file bytes then BSS) and
/// read-only (r--, 1 page, no file bytes). 6 frames with stack and challenge.
pub fn three() -> (Vec<Seg>, u64, usize) {
    let segs = vec![
        Seg {
            va: BASE,
            mem: PAGE,
            off: 0,
            file: 0x1000,
            max: 5,
            init: 5,
        },
        Seg {
            va: BASE + PAGE,
            mem: 2 * PAGE,
            off: PAGE,
            file: 0x100,
            max: 3,
            init: 3,
        },
        Seg {
            va: BASE + 4 * PAGE,
            mem: PAGE,
            off: 0,
            file: 0,
            max: 1,
            init: 1,
        },
    ];
    (segs, BASE + 0x400, (PAGE + 0x100) as usize)
}
pub const THREE_FRAMES: usize = 6;

pub fn image_three(hostile: bool) -> Vec<u8> {
    let (s, pc, len) = three();
    macho(&s, pc, len, hostile)
}

pub fn plan(b: &[u8]) -> SegmentPlan {
    tirol_image::parse(b).expect("A05 accepts the test image")
}

/// Fails the `fail_at`-th allocation (0-based).
pub struct FailingFrames<'a, F> {
    pub inner: &'a mut F,
    pub calls: usize,
    pub fail_at: usize,
}
impl<F: FrameSource> FrameSource for FailingFrames<'_, F> {
    fn granule(&self) -> Granule {
        self.inner.granule()
    }
    fn alloc(&mut self, owner: Asid) -> core::result::Result<u64, Error> {
        let n = self.calls;
        self.calls += 1;
        if n == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        self.inner.alloc(owner)
    }
    fn free(&mut self, owner: Asid, pa: u64) -> core::result::Result<(), Error> {
        self.inner.free(owner, pa)
    }
    fn claim_asid(&mut self, a: Asid) -> core::result::Result<(), Error> {
        self.inner.claim_asid(a)
    }
    fn release_asid(&mut self, a: Asid) -> core::result::Result<(), Error> {
        self.inner.release_asid(a)
    }
}

/// Fails the `zero_at`-th zero-fill or the `write_at`-th write (0-based).
pub struct FailingMem<'a, M> {
    pub inner: &'a mut M,
    pub zeros: usize,
    pub writes: usize,
    pub zero_at: usize,
    pub write_at: usize,
}
impl<'a, M> FailingMem<'a, M> {
    pub fn new(inner: &'a mut M, zero_at: usize, write_at: usize) -> Self {
        FailingMem {
            inner,
            zeros: 0,
            writes: 0,
            zero_at,
            write_at,
        }
    }
}
impl<M: PhysMem> PhysMem for FailingMem<'_, M> {
    fn zero(&mut self, pa: u64, len: u64) -> core::result::Result<(), Error> {
        let n = self.zeros;
        self.zeros += 1;
        if n == self.zero_at {
            return Err(Error::Range);
        }
        self.inner.zero(pa, len)
    }
    fn read(&self, pa: u64, b: &mut [u8]) -> core::result::Result<(), Error> {
        self.inner.read(pa, b)
    }
    fn write(&mut self, pa: u64, d: &[u8]) -> core::result::Result<(), Error> {
        let n = self.writes;
        self.writes += 1;
        if n == self.write_at {
            return Err(Error::Range);
        }
        self.inner.write(pa, d)
    }
}

/// Every frame a trace mapped is released after the space's ASID was invalidated, and the
/// trace maps nothing afterwards.
pub fn trace_released_all(t: &[Action]) {
    let inv = t
        .iter()
        .position(|a| matches!(a, Action::InvalidateAsid { .. }))
        .expect("address space invalidated");
    for a in t {
        if let Action::Map { pa, .. } = a {
            let rel = t
                .iter()
                .position(|b| *b == Action::FrameReleased { pa: *pa });
            assert!(
                rel.is_some_and(|r| r > inv),
                "frame {pa:#x} not released after invalidation"
            );
        }
    }
}
