//! F03 against a real B05 task on the host: A06 frames, memory and HW record.
use tirol_image::parse;
use tirol_memory::{Action, FrameAllocator, Granule, HwSink, SliceMemory};
use tirol_tasks::{launch, Config, Task, A06};
use tirol_threads::sched::{Call, Error, Pick, Resources, Scheduler, State, Wait};
use tirol_threads::state::{FpState, ThreadContext};
use tirol_threads::user::{ulock_wait_user, WaitError};
use tirol_threads_b05::{
    end_process, first_thread, map_thread_stack, unmap_thread_stack, TaskWords, FIRST_THREAD,
};

const PAGE: u64 = 0x4000;
const RAM: u64 = 0x4000_0000;
const FRAMES: usize = 32;
const P: usize = 64;
const TEXT: u64 = 0x10_0000;
const PC: u64 = TEXT + 0x1000;
const MARK: u64 = 0xf03_f03_f03;
const CHAL: [u8; 16] = *b"f03-challenge-16";

type S = Scheduler<ThreadContext, 4>;

struct Log(Vec<Action>);
impl HwSink for Log {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

/// One-page executable image: header, one r-x segment covering the file,
/// thread state with `PC`, and `MARK` at `PC`.
fn image() -> Vec<u8> {
    let mut b = vec![0u8; PAGE as usize];
    let w32 = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let w64 = |b: &mut Vec<u8>, at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    let (seg, thr) = (32usize, 32 + 72);
    for (at, v) in [
        (0, 0xfeed_facf),
        (4, 0x0100_000c),
        (8, 0),
        (12, 2),
        (16, 2),
        (20, 72 + 288),
    ] {
        w32(&mut b, at, v);
    }
    w32(&mut b, seg, 0x19);
    w32(&mut b, seg + 4, 72);
    b[seg + 8..seg + 14].copy_from_slice(b"__TEXT");
    w64(&mut b, seg + 24, TEXT);
    w64(&mut b, seg + 32, PAGE);
    w64(&mut b, seg + 40, 0);
    w64(&mut b, seg + 48, PAGE);
    w32(&mut b, seg + 56, 5);
    w32(&mut b, seg + 60, 5);
    w32(&mut b, thr, 5);
    w32(&mut b, thr + 4, 288);
    w32(&mut b, thr + 8, 6);
    w32(&mut b, thr + 12, 68);
    w64(&mut b, thr + 272, PC);
    w64(&mut b, (PC - TEXT) as usize, MARK);
    b
}

struct World {
    ram: Vec<u8>,
    frames: FrameAllocator<FRAMES>,
    hw: Log,
}

impl World {
    fn new() -> Self {
        Self {
            ram: vec![0; FRAMES * PAGE as usize],
            frames: FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap(),
            hw: Log(Vec::new()),
        }
    }
    fn launch(&mut self, asid: u16) -> Task<P> {
        let img = image();
        let plan = parse(&img).expect("A05 accepts the image");
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        let mut be = A06 {
            frames: &mut self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        };
        launch::<P>(&img, &plan, &Config::V0, &CHAL, 7, asid, &mut be).expect("B05 launches")
    }
    /// Run `f` with the task's user-word reader.
    fn words<R>(
        &mut self,
        task: &Task<P>,
        f: impl FnOnce(&TaskWords<'_, P, SliceMemory<'_>>) -> R,
    ) -> R {
        let mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        f(&TaskWords {
            space: task.space(),
            mem: &mem,
        })
    }
    fn end(
        &mut self,
        s: &mut S,
        task: Task<P>,
        released: &mut Vec<Resources>,
    ) -> tirol_threads_b05::End {
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        let mut be = A06 {
            frames: &mut self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        };
        end_process(s, task, &mut be, |r| released.push(r)).expect("clean destroy")
    }
}

fn started(task: &Task<P>) -> S {
    let mut s = S::new(
        ThreadContext::from_entry(tirol_traps::TrapFrame::zeroed()),
        4,
    );
    let main = first_thread(&mut s, task).unwrap();
    assert_eq!(
        s.pick(),
        Pick::Switch {
            save: None,
            load: main.slot
        }
    );
    s
}

#[test]
fn first_thread_is_the_launch_frame() {
    let mut w = World::new();
    let task = w.launch(3);
    let mut s = started(&task);
    let ctx = *s.ctx(s.current_slot().unwrap());
    assert_eq!(ctx.frame, *task.frame());
    assert_eq!(ctx.frame.elr_el1, PC);
    assert_eq!(ctx.frame.sp_el0, Config::V0.stack_top);
    assert_eq!(ctx.frame.x[0], Config::V0.challenge_va);
    assert_eq!(ctx.frame.x[1], 16);
    assert_eq!(ctx.fp, FpState::ZERO);
    assert_eq!(ctx.tls, Default::default());
    let mut rel = Vec::new();
    let end = w.end(&mut s, task, &mut rel);
    assert_eq!((end.reaped, end.released), (1, 1));
    assert_eq!(rel, vec![FIRST_THREAD]);
    assert_eq!(w.frames.live_frames(), 0);
}

#[test]
fn ulock_compares_through_copy_in() {
    let mut w = World::new();
    let task = w.launch(3);
    let top = Config::V0.stack_top;
    let chal = Config::V0.challenge_va;
    let chal_word = u64::from_le_bytes(CHAL[..8].try_into().unwrap());

    // Readable words: text (r-x), challenge (r--), stack (rw-, zeroed).
    for (va, now) in [(PC, MARK), (chal, chal_word), (top - 8, 0)] {
        let mut s = started(&task);
        let cur = s.current_slot().unwrap();
        assert_eq!(
            w.words(&task, |m| ulock_wait_user(&mut s, m, va, now ^ 1)),
            Err(WaitError::Sched(Error::Again)),
            "{va:#x}"
        );
        assert_eq!(s.state(cur), State::Running);
        assert_eq!(
            w.words(&task, |m| ulock_wait_user(&mut s, m, va, now)),
            Ok(Call::Blocked),
            "{va:#x}"
        );
        assert_eq!(s.state(cur), State::Blocked(Wait::Ulock(va)));
        s.teardown();
    }

    // Unreadable: guard page, null page region, unmapped window, beyond the
    // window, the kernel half. Each faults and changes nothing; a pending
    // cancel survives the fault.
    let guard = top - 2 * PAGE;
    for va in [
        guard,
        guard + PAGE - 8,
        0,
        0x4000,
        TEXT + PAGE,
        1 << 47,
        u64::MAX - 7,
    ] {
        let mut s = started(&task);
        let cur = s.current_slot().unwrap();
        s.cancel(s.tid(cur)).unwrap();
        let before = s.check();
        assert_eq!(
            w.words(&task, |m| ulock_wait_user(&mut s, m, va, 0)),
            Err(WaitError::Fault),
            "{va:#x}"
        );
        assert_eq!(s.state(cur), State::Running);
        assert_eq!(s.check(), before);
        assert_eq!(
            s.testcancel(),
            Err(Error::Canceled),
            "{va:#x}: fault consumed the cancel"
        );
        s.teardown();
    }
    let mut s = started(&task);
    assert_eq!(
        w.words(&task, |m| ulock_wait_user(&mut s, m, top - 12, 0)),
        Err(WaitError::Misaligned)
    );
    let mut rel = Vec::new();
    w.end(&mut s, task, &mut rel);
    assert_eq!(w.frames.live_frames(), 0);
}

#[test]
fn process_end_reaps_threads_before_the_space() {
    let mut w = World::new();
    let base = w.frames.live_frames();
    let task = w.launch(5);
    let mapped = w.frames.live_frames() - base;
    assert!(mapped >= 3, "text, stack and challenge pages");
    let top = Config::V0.stack_top;
    let mut s = started(&task);
    let a = s
        .spawn(
            ThreadContext::new_user(PC, top - 0x100, Default::default()),
            Resources {
                stack: 0xa,
                tls: 0xa1,
            },
        )
        .unwrap();
    let b = s
        .spawn(
            ThreadContext::new_user(PC, top - 0x200, Default::default()),
            Resources {
                stack: 0xb,
                tls: 0xb1,
            },
        )
        .unwrap();
    let _c = s
        .spawn(
            ThreadContext::new_user(PC, top - 0x300, Default::default()),
            Resources {
                stack: 0xc,
                tls: 0xc1,
            },
        )
        .unwrap();
    // main blocks on its zeroed stack word, a parks, b exits undetached, c stays runnable.
    assert_eq!(
        w.words(&task, |m| ulock_wait_user(&mut s, m, top - 8, 0)),
        Ok(Call::Blocked)
    );
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == a.slot));
    assert_eq!(s.park(), Ok(Call::Blocked));
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == b.slot));
    s.exit(tirol_threads::sched::ExitStatus::Value(9)).unwrap();
    assert_eq!((s.live(), s.used()), (3, 4)); // b is an unjoined zombie

    let mut rel = Vec::new();
    let end = w.end(&mut s, task, &mut rel);
    assert_eq!(end.reaped, 4);
    assert_eq!(end.released, 4);
    rel.sort_by_key(|r| r.stack);
    assert_eq!(
        rel.iter().map(|r| r.stack).collect::<Vec<_>>(),
        [0, 0xa, 0xb, 0xc]
    );
    assert_eq!(end.task.pid, 7);
    assert_eq!(end.task.frames_released, mapped);
    assert_eq!(w.frames.live_frames(), base);
    assert_eq!((s.used(), s.held_resources()), (0, 0));

    // The ASID is free again: the same ASID relaunches and ends clean.
    let again = w.launch(5);
    let mut s = started(&again);
    w.end(&mut s, again, &mut rel);
    assert_eq!(w.frames.live_frames(), base);
}

// F03-2 / B05-1: a second thread on its own stack (was blocked/second_stack.rs).

const TOP2: u64 = Config::V0.stack_top - 2 * PAGE;

impl World {
    fn be<R>(
        &mut self,
        f: impl FnOnce(&mut A06<'_, FrameAllocator<FRAMES>, SliceMemory<'_>, Log>) -> R,
    ) -> R {
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        f(&mut A06 {
            frames: &mut self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        })
    }
}

#[test]
fn second_thread_gets_its_own_stack_and_returns_it() {
    let mut w = World::new();
    let mut task = w.launch(3);
    let base = w.frames.live_frames();
    let r = w
        .be(|be| map_thread_stack(&mut task, be, TOP2))
        .expect("stack maps");
    assert_eq!(
        r,
        Resources {
            stack: TOP2,
            tls: 0
        }
    );
    assert_eq!(w.frames.live_frames(), base + 1);
    let (pa2, perm) = task.space().translate(TOP2 - PAGE).unwrap();
    assert_eq!(perm, tirol_memory::Perm::RW);
    let (pa1, _) = task.space().translate(Config::V0.stack_top - PAGE).unwrap();
    assert_ne!(pa1, pa2, "own frame, not the first thread's");
    assert_eq!(
        task.space().translate(TOP2 - 2 * PAGE),
        None,
        "guard unbacked"
    );

    let mut s = started(&task);
    let mut ctx = ThreadContext::from_entry(*task.frame());
    ctx.frame.sp_el0 = TOP2;
    let t2 = s.spawn(ctx, r).unwrap();
    assert_eq!(s.ctx(t2.slot).frame.sp_el0, TOP2);
    s.teardown();
    let mut n = 0;
    while let Some(rel) = s.take_released() {
        w.be(|be| unmap_thread_stack(&mut task, be, rel)).unwrap();
        n += 1;
    }
    assert_eq!(n, 2, "main (no stack of its own) and the second thread");
    assert_eq!(w.frames.live_frames(), base, "stack frame back by unmap");
    assert_eq!(task.space().translate(TOP2 - PAGE), None);
    assert_eq!(task.space().guard_pages(), 1, "only B05's guard is left");
    let mut rel = Vec::new();
    let end = w.end(&mut s, task, &mut rel);
    assert_eq!(end.task.handles_left, 0);
    assert_eq!(w.frames.live_frames(), 0);
}

#[test]
fn overlapping_or_misaligned_stack_is_refused_without_a_leak() {
    let mut w = World::new();
    let mut task = w.launch(3);
    let base = w.frames.live_frames();
    let (mapped, guards) = (task.space().mapped_pages(), task.space().guard_pages());
    // Top of B05's stack (overlaps it), guard landing on B05's stack page,
    // over the challenge, misaligned, zero.
    for top in [
        Config::V0.stack_top,
        Config::V0.stack_top + PAGE,
        Config::V0.challenge_va + PAGE,
        TOP2 - 8,
        0,
    ] {
        assert_eq!(
            w.be(|be| map_thread_stack(&mut task, be, top)),
            Err(tirol_memory::Error::Range),
            "{top:#x}"
        );
        assert_eq!(w.frames.live_frames(), base, "{top:#x}");
        assert_eq!(
            (task.space().mapped_pages(), task.space().guard_pages()),
            (mapped, guards),
            "{top:#x}"
        );
    }
    // A stack that was never mapped cannot be unmapped.
    assert_eq!(
        w.be(|be| unmap_thread_stack(
            &mut task,
            be,
            Resources {
                stack: TOP2,
                tls: 0
            }
        )),
        Err(tirol_memory::Error::Range)
    );
    let mut s = started(&task);
    let end = w.end(&mut s, task, &mut Vec::new());
    assert_eq!(end.task.frames_released, base);
    assert_eq!(w.frames.live_frames(), 0);
}
