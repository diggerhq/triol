//! Host tests of the router over B02's TrapFrame and K04's real engine.
//! The features `neg-374-as-369` and `neg-stale-resume` must make named
//! tests here fail (check.sh asserts which).

use tirol_bsd::frame::SPSR_C;
use tirol_bsd::TrapFrame;
use tirol_kevent_ext::abi::{errno::*, *};
use tirol_kevent_ext::calls::UserMem;
use tirol_kevent_ext::engine::{Engine, Files, Ports, Probe, Rcv, Wake};
use tirol_kevent_syscalls::{claim, resume, route, Ctx, Outcome};

const BASE: u64 = 0x1000_0000;
const CHANGES: u64 = BASE;
const EVENTS: u64 = BASE + 0x1000;
const KQ: i32 = 5;
/// ESR_EL1 for `svc #0x80` from AArch64 (EC 0x15, IL set).
const ESR_SVC80: u64 = 0x15 << 26 | 1 << 25 | 0x80;

struct Mem(Vec<u8>);
impl Mem {
    fn range(&self, va: u64, n: usize) -> Option<std::ops::Range<usize>> {
        let o = va.checked_sub(BASE)? as usize;
        let e = o.checked_add(n)?;
        (e <= self.0.len()).then_some(o..e)
    }
}
impl UserMem for Mem {
    fn read(&self, va: u64, b: &mut [u8]) -> bool {
        self.range(va, b.len())
            .map(|r| b.copy_from_slice(&self.0[r]))
            .is_some()
    }
    fn write(&mut self, va: u64, b: &[u8]) -> bool {
        match self.range(va, b.len()) {
            Some(r) => {
                self.0[r].copy_from_slice(b);
                true
            }
            None => false,
        }
    }
}

struct NoFiles;
impl Files for NoFiles {
    fn probe(&self, _: i32) -> Option<Probe> {
        None
    }
}
struct NoPorts;
impl Ports for NoPorts {
    fn queued(&self, _: u32) -> Option<usize> {
        None
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        unreachable!()
    }
}

struct World {
    eng: Engine<4, 16, 4>,
    mem: Mem,
    wakes: Vec<Wake>,
}

impl World {
    fn new() -> Self {
        let mut eng = Engine::new(125, 3);
        eng.kqueue(KQ).unwrap();
        World {
            eng,
            mem: Mem(vec![0; 0x2000]),
            wakes: Vec::new(),
        }
    }
    fn route(&mut self, esr: u64, f: &mut TrapFrame) -> Option<Outcome> {
        let wakes = &mut self.wakes;
        let mut w = |x| wakes.push(x);
        route(
            esr,
            f,
            Ctx {
                eng: &mut self.eng,
                files: &NoFiles,
                ports: &mut NoPorts,
                mem: &mut self.mem,
                now: 0,
                wake: &mut w,
            },
        )
    }
    fn resume(&mut self, f: &mut TrapFrame, p: tirol_kevent_syscalls::Parked) -> Outcome {
        let wakes = &mut self.wakes;
        let mut w = |x| wakes.push(x);
        resume(
            f,
            p,
            Ctx {
                eng: &mut self.eng,
                files: &NoFiles,
                ports: &mut NoPorts,
                mem: &mut self.mem,
                now: 0,
                wake: &mut w,
            },
        )
    }
}

fn frame(nr: u64, a: [u64; 8]) -> TrapFrame {
    let mut f = TrapFrame::default();
    f.w[..8].copy_from_slice(&a);
    f.w[16] = nr;
    f
}

fn user(flags: u16, fflags: u32) -> Kev {
    Kev {
        ident: 7,
        filter: EVFILT_USER,
        flags,
        fflags,
        udata: 0xfeed,
        ..Kev::default()
    }
}

fn ok(f: &TrapFrame) -> u64 {
    assert_eq!(f.w[33] & SPSR_C, 0, "carry set, x0 = {}", f.w[0]);
    assert_eq!(f.w[1], 0);
    f.w[0]
}

fn err(f: &TrapFrame) -> i32 {
    assert_ne!(f.w[33] & SPSR_C, 0, "carry clear, x0 = {}", f.w[0]);
    f.w[0] as i32
}

#[test]
fn unowned_numbers_return_none() {
    let mut w = World::new();
    for nr in [
        1u64,
        4,
        20,
        363, // F07 kevent
        368,
        370,
        373,
        376,
        0,               // indirect
        0x1_0000_0171,   // 369 with high bits: B02 decodes strictly
        (-31i64) as u64, // Mach mach_msg
        (-369i64) as u64,
        0x8000_0000, // machdep
    ] {
        let mut f = frame(nr, [KQ as u64, CHANGES, 0, EVENTS, 1, 0, 0, 0]);
        let before = f;
        assert_eq!(w.route(ESR_SVC80, &mut f), None, "x16 = {nr:#x}");
        assert_eq!(f, before, "frame touched for x16 = {nr:#x}");
    }
    // Owned number, wrong SVC immediate or not an SVC at all.
    let mut f = frame(369, [KQ as u64, CHANGES, 0, EVENTS, 1, 0, 0, 0]);
    assert_eq!(w.route(0x15 << 26 | 1 << 25, &mut f), None);
    assert_eq!(w.route(0x24 << 26 | 1 << 25 | 0x80, &mut f), None);
    assert_eq!(claim(ESR_SVC80, &f), Some(369));
    assert!(w.wakes.is_empty());
}

#[test]
fn kevent64_blocks_and_resume_rereads_the_eventlist() {
    let mut w = World::new();
    w.mem.write(CHANGES, &user(EV_ADD | EV_CLEAR, 0).encode64());
    let mut a = frame(369, [KQ as u64, CHANGES, 1, EVENTS, 1, 0, 0, 0]);
    let Some(Outcome::Block(p)) = w.route(ESR_SVC80, &mut a) else {
        panic!("kevent64 with nothing pending must block")
    };
    assert_eq!(p.nr(), 369);
    // A second thread triggers it through kevent64 with no event list.
    w.mem
        .write(CHANGES + 0x800, &user(0, NOTE_TRIGGER).encode64());
    let mut b = frame(369, [KQ as u64, CHANGES + 0x800, 1, 0, 0, 0, 0, 0]);
    assert_eq!(w.route(ESR_SVC80, &mut b), Some(Outcome::Resume));
    assert_eq!(ok(&b), 0);
    assert_eq!(w.wakes, vec![Wake::Wait(p.id())]);
    // Poison the event list: resume must write it again.
    w.mem.write(EVENTS, &[0xaa; KEVENT64_SIZE]);
    assert_eq!(w.resume(&mut a, p), Outcome::Resume);
    assert_eq!(ok(&a), 1, "resume returned no events");
    let mut got = [0u8; KEVENT64_SIZE];
    assert!(w.mem.read(EVENTS, &mut got));
    let e = Kev::decode64(&got);
    assert_eq!((e.ident, e.filter, e.udata), (7, EVFILT_USER, 0xfeed));
}

#[test]
fn kevent_qos_uses_the_qos_layout_and_flags_in_x7() {
    let mut w = World::new();
    w.mem
        .write(CHANGES, &user(EV_ADD | EV_CLEAR, NOTE_TRIGGER).encode_qos());
    // data_out / data_available in x5 / x6 are garbage on purpose: only
    // KEVENT_FLAG_IMMEDIATE in x7 keeps this from blocking.
    let mut f = frame(
        374,
        [
            KQ as u64 | 0xdead_0000_0000,
            CHANGES,
            1,
            EVENTS,
            1,
            0x55,
            0x66,
            u64::from(KEVENT_FLAG_IMMEDIATE),
        ],
    );
    assert_eq!(w.route(ESR_SVC80, &mut f), Some(Outcome::Resume));
    assert_eq!(ok(&f), 1);
    let mut got = [0u8; KEVENT_QOS_SIZE];
    assert!(w.mem.read(EVENTS, &mut got));
    let e = Kev::decode_qos(&got);
    assert_eq!((e.ident, e.filter, e.udata), (7, EVFILT_USER, 0xfeed));
}

#[test]
fn kevent_id_takes_a_64_bit_workloop_id() {
    let mut w = World::new();
    let id = 0xb0b1_0000_0001u64;
    w.mem
        .write(CHANGES, &user(EV_ADD | EV_CLEAR, NOTE_TRIGGER).encode_qos());
    let fl = KEVENT_FLAG_WORKLOOP | KEVENT_FLAG_IMMEDIATE;
    let mut f = frame(375, [id, CHANGES, 1, EVENTS, 1, 0, 0, u64::from(fl)]);
    assert_eq!(w.route(ESR_SVC80, &mut f), Some(Outcome::Resume));
    assert_eq!(ok(&f), 1);
    // The workloop exists under the full 64-bit id, not its low 32 bits.
    let must =
        u64::from(KEVENT_FLAG_WORKLOOP | KEVENT_FLAG_IMMEDIATE | KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST);
    let mut g = frame(375, [id as u32 as u64, CHANGES, 0, EVENTS, 0, 0, 0, must]);
    assert_eq!(w.route(ESR_SVC80, &mut g), Some(Outcome::Resume));
    assert_eq!(err(&g), ENOENT);
}

#[test]
fn errors_use_b02_carry_convention() {
    let mut w = World::new();
    // nevents is a C int: 0xffffffff is -1.
    let mut f = frame(369, [KQ as u64, CHANGES, 0, EVENTS, 0xffff_ffff, 0, 0, 0]);
    f.w[1] = 0x1234;
    assert_eq!(w.route(ESR_SVC80, &mut f), Some(Outcome::Resume));
    assert_eq!(err(&f), EINVAL);
    assert_eq!(f.w[1], 0);
    // High bits of an int argument are ignored (nevents = 0).
    let mut g = frame(369, [KQ as u64, CHANGES, 0, EVENTS, 0x7_0000_0000, 0, 0, 0]);
    assert_eq!(w.route(ESR_SVC80, &mut g), Some(Outcome::Resume));
    assert_eq!(ok(&g), 0);
    // Not a kqueue.
    let mut h = frame(369, [9, CHANGES, 0, EVENTS, 0, 0, 0, 0]);
    assert_eq!(w.route(ESR_SVC80, &mut h), Some(Outcome::Resume));
    assert_eq!(err(&h), EBADF);
}
