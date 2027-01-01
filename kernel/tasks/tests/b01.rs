//! Launch and exit through B01's `kernel/mmu` machine: real 16 KiB stage-1 tables,
//! W^X kernel aliases and table release. Only RAM and the TLB/cache instructions are
//! host doubles (sparse memory, counting `Arch`).
mod common;
use common::*;
use std::cell::RefCell;
use std::collections::HashMap;
use tirol_memory::{Asid, Error as MemError, FrameAllocator, FrameSource, Granule, Perm};
use tirol_mmu::desc::{self, Prot, KOFF};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{alias, Arch, Machine, Memory};
use tirol_tasks::*;

const USER: u64 = 0x4000_0000;
const TABLES: u64 = 0x4800_0000;
const KTABLES: u64 = 0x4c00_0000;

#[derive(Default)]
struct Ram(HashMap<u64, Vec<u8>>);
impl Ram {
    fn byte(&self, pa: u64) -> u8 {
        self.0
            .get(&(pa & !(PAGE - 1)))
            .map_or(0, |p| p[(pa & (PAGE - 1)) as usize])
    }
    fn set(&mut self, pa: u64, b: u8) {
        let p = self
            .0
            .entry(pa & !(PAGE - 1))
            // Fresh RAM is not zero: zero-fill must be explicit.
            .or_insert_with(|| vec![0xAA; PAGE as usize]);
        p[(pa & (PAGE - 1)) as usize] = b;
    }
}
impl Memory for Ram {
    fn load(&self, pa: u64) -> u64 {
        u64::from_le_bytes(core::array::from_fn(|i| self.byte(pa + i as u64)))
    }
    fn store(&mut self, pa: u64, v: u64) {
        for (i, b) in v.to_le_bytes().iter().enumerate() {
            self.set(pa + i as u64, *b);
        }
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> tirol_memory::Result<()> {
        for (i, x) in buf.iter_mut().enumerate() {
            *x = self.byte(pa + i as u64);
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> tirol_memory::Result<()> {
        for (i, b) in data.iter().enumerate() {
            self.set(pa + i as u64, *b);
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> tirol_memory::Result<()> {
        for i in 0..len {
            self.set(pa + i, 0);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Cpu {
    tlbi_asid: Vec<Asid>,
    syncs: usize,
}
impl Arch for Cpu {
    fn tlbi_va(&mut self, _: Asid, _: u64) {}
    fn tlbi_kva(&mut self, _: u64) {}
    fn tlbi_asid(&mut self, a: Asid) {
        self.tlbi_asid.push(a);
    }
    fn barrier(&mut self) {}
    fn sync_icache(&mut self, _: u64, _: u64) {
        self.syncs += 1;
    }
    fn set_ttbr0(&mut self, _: u64) {}
}

/// Never-freed pool for the kernel's own tables (the harness's static pool in the guest).
struct Bump(u64);
impl FrameSource for Bump {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> tirol_memory::Result<u64> {
        self.0 += PAGE;
        Ok(self.0 - PAGE)
    }
    fn free(&mut self, _: Asid, _: u64) -> tirol_memory::Result<()> {
        Err(MemError::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Ok(())
    }
}

type M = Machine<Ram, Cpu>;

struct World {
    m: RefCell<M>,
    frames: FrameAllocator<FRAMES>,
    tables: FrameAllocator<32>,
}

/// Kernel root with a read-write linear map (KVA = PA + KOFF) of the user-frame and
/// user-table pools, as B01's kmap gives the kernel for free RAM.
fn world() -> World {
    let mut ram = Ram::default();
    let mut pool = Bump(KTABLES);
    let kroot = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let empty = table::new_table(&mut ram, &mut pool, 1).unwrap();
    for (base, n) in [(USER, FRAMES as u64), (TABLES, 32)] {
        for i in 0..n {
            let pa = base + i * PAGE;
            let mut c = table::Created::default();
            table::ensure(&mut ram, &mut pool, 1, kroot, pa + KOFF, &mut c).unwrap();
            table::install(
                &mut ram,
                kroot,
                pa + KOFF,
                desc::page(pa, Prot::K_RW, true).unwrap(),
            )
            .unwrap();
        }
    }
    World {
        m: RefCell::new(Machine::new(ram, Cpu::default(), kroot, empty)),
        frames: FrameAllocator::new(Granule::K16, USER, FRAMES as u64 * PAGE, &[]).unwrap(),
        tables: FrameAllocator::new(Granule::K16, TABLES, 32 * PAGE, &[]).unwrap(),
    }
}

fn run<F: FrameSource, T: FrameSource>(
    m: &RefCell<M>,
    frames: &mut F,
    tables: &mut T,
    img: &[u8],
    asid: Asid,
) -> Result<Task<SLOTS>> {
    let p = plan(img);
    launch::<SLOTS>(
        img,
        &p,
        &Config::V0,
        &CHALLENGE,
        7,
        asid,
        &mut B01 {
            machine: m,
            frames,
            tables,
        },
    )
}

fn uwalk(w: &World, asid: Asid, va: u64) -> Walk {
    let m = w.m.borrow();
    table::walk(&m.mem, m.root(asid).unwrap(), va)
}
fn kprot(w: &World, pa: u64) -> Option<Prot> {
    let m = w.m.borrow();
    match table::walk(&m.mem, m.kroot, pa + KOFF) {
        Walk::Page { desc: d, .. } => desc::prot_of(d),
        _ => None,
    }
}
fn alias_ok(w: &World) {
    let m = w.m.borrow();
    let mut roots = [0; 4];
    let n = m.roots(&mut roots);
    alias::check(&m.mem, m.kroot, &roots[..n]).expect("no W+X alias");
}
fn clean(w: &World, what: &str) {
    assert_eq!(w.frames.live_frames(), 0, "{what}: user frames");
    assert_eq!(w.frames.live_asids(), 0, "{what}: ASIDs");
    assert_eq!(w.tables.live_frames(), 0, "{what}: translation tables");
    let m = w.m.borrow();
    assert!(m.root(3).is_err(), "{what}: root table");
    assert_eq!(m.exec_frames(), 0, "{what}: executable-frame registry");
    assert!(m.error.is_none(), "{what}: sticky machine error");
    drop(m);
    alias_ok(w);
}

#[test]
fn launch_builds_real_tables_and_exit_frees_them() {
    let mut w = world();
    let img = image_three(true);
    let (segs, pc, _) = three();
    let t = run(&w.m, &mut w.frames, &mut w.tables, &img, 3).unwrap();
    let f = t.frame();
    assert_eq!(
        (f.elr_el1, f.sp_el0, f.spsr_el1),
        (pc, Config::V0.stack_top, 0)
    );
    assert_eq!((f.x[0], f.x[1]), (Config::V0.challenge_va, 16));
    assert!(f.x[2..].iter().all(|&r| r == 0));

    let page = |va: u64| match uwalk(&w, 3, va) {
        Walk::Page { desc: d, pa } => (pa, desc::prot_of(d).unwrap()),
        other => panic!("{va:#x}: {other:?}"),
    };
    let stack = Config::V0.stack_top - PAGE;
    let chal = Config::V0.challenge_va;
    // Descriptors in the real tables match A06's record, and A06 matches the plan.
    for (va, perm, prot) in [
        (segs[0].va, Perm::RX, Prot::U_RX),
        (segs[1].va, Perm::RW, Prot::U_RW),
        (segs[1].va + PAGE, Perm::RW, Prot::U_RW),
        (segs[2].va, Perm::R, Prot::U_R),
        (stack, Perm::RW, Prot::U_RW),
        (chal, Perm::R, Prot::U_R),
    ] {
        let (pa, p) = page(va);
        assert_eq!(p, prot, "{va:#x}");
        assert_eq!(t.space().translate(va), Some((pa, perm)), "{va:#x}");
    }
    assert!(
        matches!(uwalk(&w, 3, stack - PAGE), Walk::Missing(_)),
        "guard page has no descriptor"
    );
    assert!(matches!(
        uwalk(
            &w,
            3,
            Config::V0.stack_top.next_multiple_of(PAGE) - 2 * PAGE
        ),
        Walk::Missing(_)
    ));

    // Bytes in RAM: text from the file, data bytes then BSS zero, read-only and stack zero.
    let (text_pa, _) = page(segs[0].va);
    let (data_pa, _) = page(segs[1].va);
    let (data2_pa, _) = page(segs[1].va + PAGE);
    let (ro_pa, _) = page(segs[2].va);
    let (stack_pa, _) = page(stack);
    let (chal_pa, _) = page(chal);
    {
        let m = w.m.borrow();
        let rd = |pa: u64, n: usize| {
            let mut b = vec![0; n];
            m.mem.read(pa, &mut b).unwrap();
            b
        };
        assert_eq!(rd(text_pa, 0x1000), img[..0x1000]);
        assert!(rd(text_pa + 0x1000, PAGE as usize - 0x1000)
            .iter()
            .all(|&b| b == 0));
        assert_eq!(
            rd(data_pa, 0x100),
            img[PAGE as usize..PAGE as usize + 0x100]
        );
        assert!(rd(data_pa + 0x100, PAGE as usize - 0x100)
            .iter()
            .all(|&b| b == 0));
        for pa in [data2_pa, ro_pa, stack_pa] {
            assert!(rd(pa, PAGE as usize).iter().all(|&b| b == 0), "{pa:#x}");
        }
        assert_eq!(rd(chal_pa, 16), CHALLENGE);
        assert!(rd(chal_pa + 16, PAGE as usize - 16).iter().all(|&b| b == 0));
        assert!(
            m.arch.syncs >= 1,
            "text synchronized before it became executable"
        );
        assert_eq!(m.exec_frames(), 1);
    }
    // W^X across mappings: the text frame's kernel alias is read-only while user-executable.
    assert_eq!(kprot(&w, text_pa), Some(Prot::K_R));
    assert_eq!(kprot(&w, data_pa), Some(Prot::K_RW));
    alias_ok(&w);
    let tables_live = w.tables.live_frames();
    assert!(
        tables_live >= 4,
        "root plus level-2/3 tables for low and high VAs"
    );

    let e = t
        .exit(&mut B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        })
        .unwrap();
    assert_eq!((e.frames_released, e.handles_left), (THREE_FRAMES, 0));
    assert_eq!(&e.closed[..e.closed_count], &[0, 1, 2]);
    assert_eq!(w.m.borrow().arch.tlbi_asid, vec![3]);
    assert_eq!(
        kprot(&w, text_pa),
        Some(Prot::K_RW),
        "alias restored on release"
    );
    clean(&w, "after exit");
}

#[test]
fn rollback_after_every_frame_and_table_allocation() {
    let img = image_three(false);
    // Allocation counts of a successful launch.
    let mut w = world();
    let t = run(&w.m, &mut w.frames, &mut w.tables, &img, 3).unwrap();
    let n_tables = w.tables.live_frames();
    t.exit(&mut B01 {
        machine: &w.m,
        frames: &mut w.frames,
        tables: &mut w.tables,
    })
    .unwrap();

    let mut seen = Vec::new();
    for fail_at in 0..THREE_FRAMES {
        let mut w = world();
        let mut f = FailingFrames {
            inner: &mut w.frames,
            calls: 0,
            fail_at,
        };
        let r = run(&w.m, &mut f, &mut w.tables, &img, 3);
        match r {
            Err(Error::Memory {
                step,
                err: MemError::OutOfMemory,
            }) => seen.push(step),
            other => panic!("frame {fail_at}: {:?}", other.err()),
        }
        clean(&w, &format!("frame {fail_at}"));
        let t = run(&w.m, &mut w.frames, &mut w.tables, &img, 3).unwrap();
        t.exit(&mut B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        })
        .unwrap();
        clean(&w, &format!("frame {fail_at} relaunch"));
    }
    assert_eq!(
        seen,
        [
            Step::Map(0),
            Step::Map(1),
            Step::Map(1),
            Step::Map(2),
            Step::Stack,
            Step::Challenge
        ]
    );
    for fail_at in 0..n_tables {
        let mut w = world();
        let mut tb = FailingFrames {
            inner: &mut w.tables,
            calls: 0,
            fail_at,
        };
        let r = run(&w.m, &mut w.frames, &mut tb, &img, 3);
        assert!(
            matches!(
                r,
                Err(Error::Memory {
                    err: MemError::OutOfMemory,
                    ..
                })
            ),
            "table {fail_at}: {:?}",
            r.err()
        );
        clean(&w, &format!("table {fail_at}"));
    }
    // One more table allocation than needed never fails.
    let mut w = world();
    let mut tb = FailingFrames {
        inner: &mut w.tables,
        calls: 0,
        fail_at: n_tables,
    };
    assert!(run(&w.m, &mut w.frames, &mut tb, &img, 3).is_ok());
}

#[test]
fn rejected_plans_touch_no_table() {
    let mut w = world();
    let img = image_three(false);
    let p = plan(&img);
    let r = launch::<SLOTS>(
        &img[..100],
        &p,
        &Config::V0,
        &CHALLENGE,
        7,
        3,
        &mut B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        },
    );
    assert!(matches!(r, Err(Error::Rejected(_))));
    clean(&w, "rejected");
}

// B05-1: a thread stack for every thread after the first, mapped into the live task
// through `Task::space_mut` and the task's backend, and returned by `Backend::unmap`.

/// Second thread's stack page and the guard below it, under the first thread's guard.
const STACK2_TOP: u64 = Config::V0.stack_top - 2 * PAGE;

fn map_stack(w: &mut World, t: &mut Task<SLOTS>, top: u64) -> tirol_memory::Result<()> {
    let mut be = B01 {
        machine: &w.m,
        frames: &mut w.frames,
        tables: &mut w.tables,
    };
    be.map_zeroed(t.space_mut(), top - PAGE, PAGE, Perm::RW, Perm::RW)?;
    let r = t.space_mut().map_guard(top - 2 * PAGE, PAGE);
    if r.is_err() {
        be.unmap(t.space_mut(), top - PAGE, PAGE)?;
    }
    r
}

fn unmap_stack(w: &mut World, t: &mut Task<SLOTS>, top: u64) -> tirol_memory::Result<()> {
    B01 {
        machine: &w.m,
        frames: &mut w.frames,
        tables: &mut w.tables,
    }
    .unmap(t.space_mut(), top - 2 * PAGE, 2 * PAGE)
}

#[test]
fn second_thread_stack_maps_unmaps_and_exit_frees_all() {
    let mut w = world();
    let img = image_three(false);
    let mut t = run(&w.m, &mut w.frames, &mut w.tables, &img, 3).unwrap();
    let base = w.frames.live_frames();
    assert_eq!(base, THREE_FRAMES);

    map_stack(&mut w, &mut t, STACK2_TOP).unwrap();
    assert_eq!(w.frames.live_frames(), base + 1, "one frame for the stack");
    assert_eq!(t.space().mapped_pages(), base + 1);
    assert_eq!(t.space().guard_pages(), 2, "B05's guard and the new one");
    let stack2 = STACK2_TOP - PAGE;
    let pa = match uwalk(&w, 3, stack2) {
        Walk::Page { desc: d, pa } => {
            assert_eq!(desc::prot_of(d), Some(Prot::U_RW));
            pa
        }
        other => panic!("second stack: {other:?}"),
    };
    assert_eq!(t.space().translate(stack2), Some((pa, Perm::RW)));
    assert!(matches!(uwalk(&w, 3, stack2 - PAGE), Walk::Missing(_)));
    {
        let m = w.m.borrow();
        let mut b = vec![1; PAGE as usize];
        m.mem.read(pa, &mut b).unwrap();
        assert!(b.iter().all(|&x| x == 0), "fresh stack is zeroed");
    }
    // The first thread's stack, guard and the challenge are untouched.
    assert_eq!(
        t.space()
            .translate(Config::V0.stack_top - PAGE)
            .map(|x| x.1),
        Some(Perm::RW)
    );
    alias_ok(&w);

    // Thread exit: stack and guard go, the frame comes back, the translation is gone.
    unmap_stack(&mut w, &mut t, STACK2_TOP).unwrap();
    assert_eq!(w.frames.live_frames(), base, "frame returned by unmap");
    assert_eq!(w.frames.owner(pa), None);
    assert_eq!(t.space().guard_pages(), 1);
    assert!(matches!(uwalk(&w, 3, stack2), Walk::Missing(_)));
    assert_eq!(t.space().translate(stack2), None);

    // A later thread reuses the span; process exit with it still mapped frees it too.
    map_stack(&mut w, &mut t, STACK2_TOP).unwrap();
    map_stack(&mut w, &mut t, STACK2_TOP - 2 * PAGE).unwrap();
    assert_eq!(w.frames.live_frames(), base + 2);
    let e = t
        .exit(&mut B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        })
        .unwrap();
    assert_eq!(e.frames_released, THREE_FRAMES + 2);
    clean(&w, "after exit with two extra stacks");
}

#[test]
fn overlapping_or_holey_stack_is_refused_without_a_leak() {
    let mut w = world();
    let img = image_three(false);
    let (segs, _, _) = three();
    let mut t = run(&w.m, &mut w.frames, &mut w.tables, &img, 3).unwrap();
    let frames = w.frames.live_frames();
    let tables = w.tables.live_frames();
    let (mapped, guards) = (t.space().mapped_pages(), t.space().guard_pages());
    let live = t.handles().live();
    let top = Config::V0.stack_top;
    // Over the first stack, its guard, the challenge and a segment: every one refused.
    for va in [
        top - PAGE,
        top - 2 * PAGE,
        Config::V0.challenge_va,
        segs[1].va,
    ] {
        let mut be = B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        };
        assert_eq!(
            be.map_zeroed(t.space_mut(), va, PAGE, Perm::RW, Perm::RW),
            Err(MemError::Range),
            "{va:#x}"
        );
        assert_eq!(
            t.space_mut().map_guard(va, PAGE),
            Err(MemError::Range),
            "guard over {va:#x}"
        );
    }
    // A stack whose guard would land on the first stack page.
    assert_eq!(map_stack(&mut w, &mut t, top + PAGE), Err(MemError::Range));
    // Unmapping a span with a hole removes nothing.
    assert_eq!(
        unmap_stack(&mut w, &mut t, STACK2_TOP),
        Err(MemError::Range)
    );
    assert_eq!(
        B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        }
        .unmap(t.space_mut(), top - 2 * PAGE, 3 * PAGE),
        Err(MemError::Range),
        "guard and stack plus an unmapped page"
    );
    // Baseline frame, table and descriptor accounting is unchanged.
    assert_eq!(w.frames.live_frames(), frames);
    assert_eq!(w.tables.live_frames(), tables);
    assert_eq!(
        (t.space().mapped_pages(), t.space().guard_pages()),
        (mapped, guards)
    );
    assert_eq!(t.handles().live(), live);
    assert!(w.m.borrow().error.is_none());
    let e = t
        .exit(&mut B01 {
            machine: &w.m,
            frames: &mut w.frames,
            tables: &mut w.tables,
        })
        .unwrap();
    assert_eq!(e.frames_released, THREE_FRAMES);
    clean(&w, "after refused mappings");
}
