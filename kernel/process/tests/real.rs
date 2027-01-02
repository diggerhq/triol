//! F06 with real process images: each image is a B05 task (A05 image, A06 frames and
//! ASID) with an F03 scheduler running its first thread, released through
//! `tirol_threads_b05::end_process`. F01 serves the file descriptors. Checks that frames,
//! ASIDs, threads and open files return to their baseline after every lifecycle.
use tirol_image::parse;
use tirol_memory::{Action, Asid, FrameAllocator, Granule, HwSink, SliceMemory};
use tirol_process::sig::*;
use tirol_process::*;
use tirol_tasks::{launch, Config, Task, A06};
use tirol_threads::sched::{Pick, Resources, Scheduler};
use tirol_threads::state::ThreadContext;
use tirol_threads_b05::{end_process, first_thread, FIRST_THREAD};
use tirol_vfs::consts::{O_CREAT, O_RDWR};
use tirol_vfs::Vfs;

const PAGE: u64 = 0x4000;
const RAM: u64 = 0x4000_0000;
const FRAMES: usize = 128;
const PT: usize = 64;
const TEXT: u64 = 0x10_0000;
const PC: u64 = TEXT + 0x1000;
const CHAL: [u8; 16] = *b"f06-challenge-16";

type S = Scheduler<ThreadContext, 4>;

struct Log(usize);
impl HwSink for Log {
    fn push(&mut self, _: Action) {
        self.0 += 1;
    }
}

/// One-page executable image (the same shape F03's B05 tests build).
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
    b
}

struct Running {
    pid: Pid,
    asid: Asid,
    task: Task<PT>,
    s: S,
}

/// The loader: paths name programs; every program is the one-page image, except
/// `/bin/bad` (truncated, refused by A05) and unknown paths (ENOENT).
struct World {
    ram: Vec<u8>,
    frames: FrameAllocator<FRAMES>,
    hw: Log,
    asids: [bool; 256],
    released: Vec<Resources>,
    ends: usize,
    /// Leak on purpose (negative control): skip `end_process` on release.
    leak: bool,
    leaked: Vec<Running>,
}

impl World {
    fn new() -> Self {
        World {
            ram: vec![0; FRAMES * PAGE as usize],
            frames: FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap(),
            hw: Log(0),
            asids: [false; 256],
            released: Vec::new(),
            ends: 0,
            leak: false,
            leaked: Vec::new(),
        }
    }
    fn baseline(&self) {
        assert_eq!(self.frames.live_frames(), 0, "frames leaked");
        assert_eq!(self.frames.live_asids(), 0, "ASIDs leaked");
        assert!(self.asids.iter().all(|a| !a));
    }
}

impl Exec for World {
    type Image = Running;
    fn load(&mut self, pid: Pid, path: &[u8], _args: &Args) -> Result<Running> {
        let img = match path {
            b"/bin/bad" => image()[..100].to_vec(),
            b"/bin/true" | b"/bin/sleep" | b"/bin/cat" | b"/bin/sh" | b"/bin/yes" => image(),
            _ => return Err(Errno::ENOENT.into()),
        };
        let plan = parse(&img).map_err(|_| Error::Errno(Errno::ENOEXEC))?;
        let asid = (1..256)
            .find(|a| !self.asids[*a])
            .ok_or(Error::Errno(Errno::EAGAIN))?;
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        let mut be = A06 {
            frames: &mut self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        };
        let task = launch::<PT>(&img, &plan, &Config::V0, &CHAL, pid, asid as Asid, &mut be)
            .map_err(|e| match e {
                tirol_tasks::Error::Rejected(_) => Error::Errno(Errno::ENOEXEC),
                tirol_tasks::Error::Memory { .. } => Error::Errno(Errno::ENOMEM),
                e => panic!("launch rollback failed: {e:?}"),
            })?;
        assert_eq!(task.pid(), pid);
        let mut s = S::new(
            ThreadContext::from_entry(tirol_traps::TrapFrame::zeroed()),
            4,
        );
        let main = first_thread(&mut s, &task).expect("first thread");
        assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == main.slot));
        self.asids[asid] = true;
        Ok(Running {
            pid,
            asid: asid as Asid,
            task,
            s,
        })
    }
    fn release(&mut self, pid: Pid, mut r: Running) {
        assert_eq!(r.pid, pid);
        if self.leak {
            self.leaked.push(r);
            return;
        }
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        let mut be = A06 {
            frames: &mut self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        };
        let released = &mut self.released;
        let end = end_process(&mut r.s, r.task, &mut be, |x| released.push(x)).expect("clean end");
        assert_eq!((end.reaped, end.released), (1, 1));
        assert_eq!(self.frames.owned_by(r.asid), 0);
        self.asids[r.asid as usize] = false;
        self.ends += 1;
    }
}

struct Sys {
    vfs: Box<Vfs>,
    t: Box<Procs<Running>>,
    w: World,
}

impl Sys {
    fn new() -> Self {
        let mut vfs = Box::new(Vfs::new());
        let t = Box::new(Procs::new(&mut vfs));
        Sys {
            vfs,
            t,
            w: World::new(),
        }
    }
    fn ok(&self) {
        self.t.check().unwrap();
        let live = (2..200).filter(|p| self.t.state(*p) == State::Live).count();
        assert_eq!(
            self.w.asids.iter().filter(|a| **a).count(),
            live,
            "one task per live process"
        );
    }
    fn clean(&self) {
        self.ok();
        assert_eq!(
            (self.t.processes(), self.t.zombies(), self.t.open_fds()),
            (1, 0, 3)
        );
        assert_eq!(self.vfs.live_open_files(), 0);
        self.w.baseline();
    }
    fn spawn(&mut self, parent: Pid, path: &[u8], a: &[FileAction<'_>]) -> Result<Pid> {
        let r = self.t.spawn(
            &mut self.vfs,
            &mut self.w,
            parent,
            path,
            &[path],
            &[b"F06=1"],
            a,
            0,
        );
        self.ok();
        r
    }
    fn reap(&mut self, parent: Pid) -> (Pid, i32) {
        match self.t.wait4(parent, WAIT_ANY, 0).unwrap() {
            Waited::Reaped { pid, status } => {
                self.ok();
                (pid, status)
            }
            w => panic!("{w:?}"),
        }
    }
}

#[test]
fn real_tasks_come_and_go() {
    let mut s = Sys::new();
    let frames_per_task = {
        let c = s.spawn(INIT, b"/bin/true", &[]).unwrap();
        let n = s.w.frames.live_frames();
        assert!(n > 0);
        let r = s.t.image(c).unwrap();
        assert_eq!(r.task.frame().elr_el1, PC, "the image's entry point");
        assert_eq!(s.t.args(c).unwrap().getenv(b"F06"), Some(&b"1"[..]));
        s.t.exit(&mut s.vfs, &mut s.w, c, 7).unwrap();
        assert_eq!(
            s.w.frames.live_frames(),
            0,
            "exit frees the task before the reap"
        );
        assert_eq!(s.reap(INIT), (c, 0x700));
        s.clean();
        n
    };
    // A tree: parent with a pipe, children writing, one killed, one grandchild orphaned.
    let (r, w) = s.t.pipe(INIT).unwrap();
    let m = s.spawn(INIT, b"/bin/sh", &[FileAction::Close(r)]).unwrap();
    let a = s
        .spawn(m, b"/bin/yes", &[FileAction::Dup2 { from: w, to: 1 }])
        .unwrap();
    let b = s
        .spawn(
            m,
            b"/bin/cat",
            &[FileAction::Open {
                fd: 5,
                path: b"f",
                oflag: O_RDWR | O_CREAT,
                mode: 0o644,
            }],
        )
        .unwrap();
    assert_eq!(s.w.frames.live_frames(), 3 * frames_per_task);
    assert_eq!(s.vfs.live_open_files(), 1);
    assert_eq!(s.t.wait4(m, WAIT_ANY, 0).unwrap(), Waited::Block);
    s.t.kill(&mut s.vfs, &mut s.w, m, b, SIGTERM).unwrap();
    assert_eq!(s.vfs.live_open_files(), 0, "killed child's file closed");
    assert_eq!(s.t.block(m), Block::None);
    assert_eq!(
        s.t.wait4(m, WAIT_ANY, 0).unwrap(),
        Waited::Reaped {
            pid: b,
            status: SIGTERM
        }
    );
    s.t.wait4(m, WAIT_ANY, 0).unwrap();
    // m killed while waiting: a goes to pid 1 and keeps running on its own task.
    s.t.kill(&mut s.vfs, &mut s.w, INIT, m, SIGKILL).unwrap();
    s.ok();
    assert_eq!(s.t.ppid(a), Some(INIT));
    assert_eq!(s.w.frames.live_frames(), frames_per_task);
    assert_eq!(s.reap(INIT), (m, SIGKILL));
    s.t.close(&mut s.vfs, INIT, w).unwrap();
    s.t.close(&mut s.vfs, INIT, r).unwrap();
    assert_eq!(
        s.t.write(&mut s.vfs, &mut s.w, a, 1, b"y").unwrap(),
        Io::Killed
    );
    assert_eq!(s.reap(INIT), (a, SIGPIPE));
    s.clean();
    assert_eq!(
        s.w.released.iter().filter(|r| **r == FIRST_THREAD).count(),
        s.w.ends
    );
}

#[test]
fn failed_loads_leave_no_task() {
    let mut s = Sys::new();
    let (r, w) = s.t.pipe(INIT).unwrap();
    for (path, want) in [
        (&b"/bin/bad"[..], Errno::ENOEXEC),
        (b"/bin/none", Errno::ENOENT),
    ] {
        let e = s.spawn(INIT, path, &[FileAction::Dup2 { from: w, to: 1 }]);
        assert_eq!(e, Err(Error::Errno(want)));
        assert_eq!(s.t.processes(), 1);
        s.w.baseline();
    }
    // Fill memory: the spawn that runs out fails with no child and no frames held.
    let mut kids = Vec::new();
    let err = loop {
        match s.spawn(INIT, b"/bin/sleep", &[FileAction::Close(r)]) {
            Ok(c) => kids.push(c),
            Err(e) => break e,
        }
    };
    assert!(
        err == Error::Errno(Errno::ENOMEM) || err == Error::Errno(Errno::EAGAIN),
        "{err:?}"
    );
    assert_eq!(s.t.processes(), 1 + kids.len());
    // exec failure on a live task keeps its task; success swaps tasks.
    let k = kids[0];
    let before = s.t.image(k).unwrap().asid;
    assert_eq!(
        s.t.execve(&mut s.vfs, &mut s.w, k, b"/bin/bad", &[b"x"], &[]),
        Err(Error::Errno(Errno::ENOEXEC))
    );
    assert_eq!(s.t.image(k).unwrap().asid, before);
    s.ok();
    for k in kids {
        s.t.kill(&mut s.vfs, &mut s.w, INIT, k, SIGKILL).unwrap();
        s.reap(INIT);
    }
    let c = s.spawn(INIT, b"/bin/sh", &[]).unwrap();
    s.t.execve(&mut s.vfs, &mut s.w, c, b"/bin/cat", &[b"cat"], &[])
        .unwrap();
    s.ok();
    assert_eq!(s.w.ends, s.w.released.len());
    s.t.exit(&mut s.vfs, &mut s.w, c, 0).unwrap();
    s.reap(INIT);
    s.t.close(&mut s.vfs, INIT, r).unwrap();
    s.t.close(&mut s.vfs, INIT, w).unwrap();
    s.clean();
}

/// Negative control: a release that does not end the task (a reap that leaks its
/// handle) must be caught by the baseline check.
#[test]
fn leaking_release_is_caught() {
    let mut s = Sys::new();
    s.w.leak = true;
    let c = s.spawn(INIT, b"/bin/true", &[]).unwrap();
    s.t.exit(&mut s.vfs, &mut s.w, c, 0).unwrap();
    s.reap_nocheck(c);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.w.baseline()));
    assert!(caught.is_err(), "the leak went unnoticed");
    // Clean up the leaked task so the test itself holds nothing.
    s.w.leak = false;
    for r in std::mem::take(&mut s.w.leaked) {
        s.w.release(r.pid, r);
    }
    s.clean();
}

impl Sys {
    fn reap_nocheck(&mut self, c: Pid) {
        assert_eq!(
            self.t.wait4(INIT, c, 0).unwrap(),
            Waited::Reaped { pid: c, status: 0 }
        );
    }
}
