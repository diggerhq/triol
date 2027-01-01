//! F04 against B05: two tasks launched by the real B05 launcher (A06 backend, one shared
//! frame pool and RAM), each bound to a Mach task. Messages are copied in and out of the
//! launched images' own data segments through the trap layer. Still host-only: the
//! trap entry itself (svc from EL0) is A07/B03 work and is not exercised here.
use tirol_mach::abi::*;
use tirol_mach::msg::*;
use tirol_mach::*;
use tirol_memory::{Action, FrameAllocator, Granule, HwSink, SliceMemory};
use tirol_tasks::{launch, Config, Task, A06};

const PAGE: u64 = 16 * 1024;
const RAM: u64 = 0x4000_0000;
const FRAMES: usize = 32;
const BASE: u64 = 0x1_0000_0000;
const TEXT: u64 = BASE;
const DATA: u64 = BASE + PAGE; // rw-, 2 pages; message buffer at its start
const RO: u64 = BASE + 3 * PAGE; // r--, 1 page
const GUARD: u64 = 0x7fff_ffff_0000 - 2 * PAGE;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

fn put32(b: &mut [u8], at: usize, x: u32) {
    b[at..at + 4].copy_from_slice(&x.to_le_bytes());
}
fn put64(b: &mut [u8], at: usize, x: u64) {
    b[at..at + 8].copy_from_slice(&x.to_le_bytes());
}

/// Minimal arm64 MH_EXECUTE: text r-x (file page 0), data rw- (2 pages, 0x40 file bytes
/// with `tag`), read-only r-- (no file bytes), LC_UNIXTHREAD at TEXT+0x400.
fn image(tag: u8) -> Vec<u8> {
    let segs: [(u64, u64, u64, u64, u32); 3] = [
        (TEXT, PAGE, 0, 0x1000, 5),
        (DATA, 2 * PAGE, PAGE, 0x40, 3),
        (RO, PAGE, 0, 0, 1),
    ];
    let mut b = vec![0u8; (PAGE + 0x40) as usize];
    b[PAGE as usize..].fill(tag);
    for (i, v) in [0xfeed_facf, 0x0100_000c, 0, 2, 4, 3 * 72 + 288, 1, 0]
        .iter()
        .enumerate()
    {
        put32(&mut b, i * 4, *v);
    }
    for (i, &(va, mem, off, file, prot)) in segs.iter().enumerate() {
        let p = 32 + i * 72;
        put32(&mut b, p, 0x19);
        put32(&mut b, p + 4, 72);
        put64(&mut b, p + 24, va);
        put64(&mut b, p + 32, mem);
        put64(&mut b, p + 40, off);
        put64(&mut b, p + 48, file);
        put32(&mut b, p + 56, prot);
        put32(&mut b, p + 60, prot);
    }
    let t = 32 + 3 * 72;
    put32(&mut b, t, 5);
    put32(&mut b, t + 4, 288);
    put32(&mut b, t + 8, 6);
    put32(&mut b, t + 12, 68);
    put64(&mut b, t + 16 + 32 * 8, TEXT + 0x400);
    b
}

fn x16(trap: u32) -> u64 {
    (-(i64::from(trap))) as u64
}

struct Sys {
    ipc: Ipc,
    mem: SliceMemory<'static>,
    frames: FrameAllocator<FRAMES>,
    tasks: Vec<(Task<16>, TaskId)>,
}

impl Sys {
    fn boot(n: usize) -> Sys {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        let mut s = Sys {
            ipc: Ipc::new(),
            mem: SliceMemory::new(RAM, ram).unwrap(),
            frames: FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap(),
            tasks: vec![],
        };
        for i in 0..n {
            let img = image(0xd0 + i as u8);
            let plan = tirol_image::parse(&img).expect("A05 accepts the image");
            let task = launch::<16>(
                &img,
                &plan,
                &Config::V0,
                &[i as u8; 16],
                10 + i as i32,
                1 + i as u16,
                &mut A06 {
                    frames: &mut s.frames,
                    mem: &mut s.mem,
                    hw: &mut NoHw,
                },
            )
            .expect("B05 launch");
            let id = s.ipc.create_task().unwrap();
            s.tasks.push((task, id));
        }
        s
    }

    fn call(&mut self, p: usize, trap: u32, args: &[u64]) -> Trap {
        let mut a = [0u64; 8];
        a[..args.len()].copy_from_slice(args);
        let (t, id) = &self.tasks[p];
        self.ipc
            .trap(*id, t.space(), &mut self.mem, x16(trap), &a, 0)
    }

    fn ret(&mut self, p: usize, trap: u32, args: &[u64]) -> u32 {
        match self.call(p, trap, args) {
            Trap::Return(v) => v as u32,
            o => panic!("trap {trap}: {o:?}"),
        }
    }

    fn get(&self, p: usize, va: u64, len: usize) -> Vec<u8> {
        let mut v = vec![0; len];
        self.tasks[p]
            .0
            .space()
            .copy_in(&self.mem, va, &mut v)
            .unwrap();
        v
    }

    fn send(
        &mut self,
        p: usize,
        buf: u64,
        remote: (u32, u8),
        local: (u32, u8),
        desc: Option<&[Desc]>,
        data: &[u8],
    ) -> Trap {
        let mut b = [0u8; MAX_SEND];
        let n = encode_send(&mut b, remote, local, 42, desc, data);
        self.tasks[p]
            .0
            .space()
            .copy_out(&mut self.mem, DATA, &b[..n])
            .unwrap();
        let args = [buf, u64::from(SEND_MSG), n as u64, 0, 0, 0, 0];
        self.call(p, TRAP_MACH_MSG, &args)
    }

    fn recv(&mut self, p: usize, buf: u64, name: u32) -> Trap {
        let args = [
            buf,
            u64::from(RCV_MSG | RCV_TIMEOUT),
            0,
            MAX_RECV as u64,
            u64::from(name),
            0,
            0,
        ];
        self.call(p, TRAP_MACH_MSG, &args)
    }
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

const OK: Trap = Trap::Return(0);

#[test]
fn round_trip_between_two_launched_tasks() {
    let mut s = Sys::boot(2);
    assert_eq!(
        s.frames.live_frames(),
        2 * 6,
        "B05: 4 image pages + stack + challenge each"
    );
    // The data segment really is the launched image (file bytes, then BSS zeros).
    assert_eq!(s.get(0, DATA, 0x40), vec![0xd0; 0x40]);
    assert_eq!(s.get(1, DATA + 0x40, 4), vec![0; 4]);

    let srv = s.ret(0, TRAP_REPLY_PORT, &[]);
    let boot = s.ipc.insert_send(s.tasks[0].1, srv, s.tasks[1].1).unwrap();
    let reply = s.ret(1, TRAP_REPLY_PORT, &[]);
    let gift = s.ret(1, TRAP_REPLY_PORT, &[]);

    // B -> A: send-once reply, a moved receive right, inline bytes from B's image.
    let d = [Desc {
        name: gift,
        disp: MOVE_RECEIVE,
    }];
    assert_eq!(
        s.send(
            1,
            DATA,
            (boot, COPY_SEND),
            (reply, MAKE_SEND_ONCE),
            Some(&d),
            b"ping"
        ),
        OK
    );
    assert_eq!(
        s.ipc.task_of_name(s.tasks[1].1, gift),
        None,
        "receive right left B"
    );

    // A receives into its own data segment; the buffer bytes come from B's message.
    assert_eq!(s.recv(0, DATA + PAGE, srv), OK);
    let m = s.get(0, DATA + PAGE, MAX_RECV);
    let size = u32_at(&m, 4) as usize;
    assert_eq!(&m[size - 4..size], b"ping");
    let a_reply = u32_at(&m, 8);
    let a_gift = u32_at(&m, 28);
    assert_ne!(a_reply, 0);
    assert_ne!(a_gift, 0);
    assert_eq!(m[20..24], 42u32.to_le_bytes());

    // A replies on the send-once right, carrying the gift's send right back.
    let d = [Desc {
        name: a_gift,
        disp: MAKE_SEND,
    }];
    assert_eq!(
        s.send(
            0,
            DATA,
            (a_reply, MOVE_SEND_ONCE),
            (0, 0),
            Some(&d),
            b"pong"
        ),
        OK
    );
    assert_eq!(
        s.ipc.task_of_name(s.tasks[0].1, a_reply),
        None,
        "send-once consumed"
    );
    assert_eq!(s.recv(1, DATA, reply), OK);
    let m = s.get(1, DATA, MAX_RECV);
    let b_send = u32_at(&m, 28);
    let size = u32_at(&m, 4) as usize;
    assert_eq!(&m[size - 4..size], b"pong");

    // B can now send to the port it gave away, and A receives it on that port.
    assert_eq!(
        s.send(1, DATA, (b_send, COPY_SEND), (0, 0), None, b"back"),
        OK
    );
    assert_eq!(s.recv(0, DATA, a_gift), OK);
    s.ipc.audit().unwrap();
    // Text and image bytes outside the buffers are untouched.
    assert_eq!(s.get(0, DATA + 0x200, 4), vec![0; 4]);
    teardown(s);
}

#[test]
fn names_do_not_cross_launched_tasks() {
    let mut s = Sys::boot(2);
    let (ta, tb) = (s.tasks[0].1, s.tasks[1].1);
    let a = s.ret(0, TRAP_REPLY_PORT, &[]);
    let a2 = s.ret(0, TRAP_REPLY_PORT, &[]);
    let b = s.ret(1, TRAP_REPLY_PORT, &[]);
    // Same number in both spaces, different ports: names are per task.
    assert_eq!(a, b);
    // A name B never received is invalid in B's space.
    let dest = Trap::Return(u64::from(SEND_INVALID_DEST));
    assert_eq!(s.send(1, DATA, (a2, MAKE_SEND), (0, 0), None, b"x"), dest);
    // B's `b` is B's own port: the message lands there, not on A's port of the same number.
    assert_eq!(s.send(1, DATA, (b, MAKE_SEND), (0, 0), None, b"x"), OK);
    assert_eq!(s.ipc.queued(tb, b), Some(1));
    assert_eq!(s.ipc.queued(ta, a), Some(0));
    assert_eq!(s.recv(0, DATA, a), Trap::Return(u64::from(RCV_TIMED_OUT)));
    teardown(s);
}

#[test]
fn launched_permissions_are_enforced() {
    let mut s = Sys::boot(2);
    let p = s.ret(0, TRAP_REPLY_PORT, &[]);
    assert_eq!(s.send(0, DATA, (p, MAKE_SEND), (0, 0), None, b"ro"), OK);
    // Receive into the read-only segment, the guard page and the text page all fault; the
    // message stays queued (F04 divergence, see README).
    for va in [RO, GUARD, TEXT] {
        assert_eq!(
            s.recv(0, va, p),
            Trap::Return(u64::from(RCV_INVALID_DATA)),
            "{va:#x}"
        );
        assert_eq!(s.ipc.queued(s.tasks[0].1, p), Some(1));
    }
    // Sending from the guard page faults before anything is queued.
    let args = [GUARD, u64::from(SEND_MSG), 32, 0, 0, 0, 0];
    assert_eq!(
        s.call(0, TRAP_MACH_MSG, &args),
        Trap::Return(u64::from(SEND_INVALID_DATA))
    );
    assert_eq!(s.recv(0, DATA, p), OK);
    teardown(s);
}

/// Mach teardown, then B05 exit: every port, message and frame is gone.
fn teardown(mut s: Sys) {
    s.ipc.audit().unwrap();
    for (task, id) in s.tasks.drain(..) {
        s.ipc.destroy_task(id);
        s.ipc.audit().unwrap();
        let e = task
            .exit(&mut A06 {
                frames: &mut s.frames,
                mem: &mut s.mem,
                hw: &mut NoHw,
            })
            .unwrap();
        assert_eq!(e.handles_left, 0);
    }
    assert_eq!(s.ipc.live_ports(), 0);
    assert_eq!(s.ipc.live_kmsgs(), 0);
    assert_eq!(s.frames.live_frames(), 0);
}
