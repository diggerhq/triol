//! Two endpoints through the trap layer with real A06 address spaces: names come from
//! `mach_reply_port`, messages are copied in and out of each task's own memory, and
//! rights move between the two name spaces. Host-level stand-in for the guest run
//! (blocked on B01/B05/A07); the transcript is pinned in `vectors/v0.json`.
mod common;
use common::*;
use std::fmt::Write;
use tirol_mach::abi::*;
use tirol_mach::msg::*;
use tirol_mach::*;

const A: usize = 0;
const B: usize = 1;
const R: u32 = MAX_RECV as u32;

struct Log(String);
impl Log {
    fn step(&mut self, who: usize, what: &str, t: Trap) -> Trap {
        let out = match t {
            Trap::Return(v) => format!("\"x0\": \"{v:#x}\""),
            Trap::Block => "\"outcome\": \"block\"".into(),
            Trap::Unsupported(u) => format!("\"unsupported\": \"{u}\""),
        };
        writeln!(
            self.0,
            "    {{\"task\": {who}, \"op\": \"{what}\", {out}}},"
        )
        .unwrap();
        t
    }
    fn msg(&mut self, who: usize, g: &Got) {
        let hex: String = g.data.iter().map(|b| format!("{b:02x}")).collect();
        let desc: Vec<String> = g
            .desc
            .iter()
            .map(|d| format!("[\"{:#x}\", {}]", d.0, d.1))
            .collect();
        writeln!(
            self.0,
            "    {{\"task\": {who}, \"got\": {{\"bits\": \"{:#x}\", \"size\": {}, \"remote\": \"{:#x}\", \"local\": \"{:#x}\", \"id\": {}, \"desc\": [{}], \"data\": \"{hex}\", \"trailer\": [{}, {}]}}}},",
            g.bits, g.size, g.remote, g.local, g.id, desc.join(", "), g.trailer.0, g.trailer.1
        )
        .unwrap();
    }
}

fn ok(t: Trap) {
    assert_eq!(t, Trap::Return(0));
}

fn got(g: &Guest, p: usize) -> Got {
    decode(&g.get(p, BUF, MAX_RECV))
}

#[test]
fn two_endpoint_round_trip() {
    let mut g = Guest::new(2);
    let mut log = Log(String::new());
    // A creates its service port; the launcher (B05 stand-in) gives B a send right.
    let srv = g.ret(A, TRAP_REPLY_PORT, &[]);
    let t = g.call(A, TRAP_REPLY_PORT, &[]);
    log.step(A, "mach_reply_port", t);
    let _spare = match t {
        Trap::Return(v) => v as u32,
        _ => unreachable!(),
    };
    let boot = g.ipc.insert_send(g.id(A), srv, g.id(B)).unwrap();
    let reply = g.ret(B, TRAP_REPLY_PORT, &[]);
    let gift = g.ret(B, TRAP_REPLY_PORT, &[]);
    g.audit();

    // 1. B -> A: send-once reply right, a moved receive right, inline "ping".
    let t = g.send(
        B,
        (boot, COPY_SEND),
        (reply, MAKE_SEND_ONCE),
        100,
        Some(&[Desc {
            name: gift,
            disp: MOVE_RECEIVE,
        }]),
        b"ping",
        0,
        0,
    );
    ok(log.step(B, "send ping", t));
    g.audit();
    let t = g.recv(A, srv, R, 0, 0);
    ok(log.step(A, "receive", t));
    let m = got(&g, A);
    log.msg(A, &m);
    assert_eq!((m.local, m.id, m.data.as_slice()), (srv, 100, &b"ping"[..]));
    assert_eq!(
        m.bits,
        u32::from(PORT_SEND_ONCE) | u32::from(PORT_SEND) << 8 | BITS_COMPLEX
    );
    assert_eq!(m.desc.len(), 1);
    assert_eq!(m.desc[0].1, PORT_RECEIVE);
    assert_eq!(m.trailer, (0, TRAILER_SIZE as u32));
    let (so, moved) = (m.remote, m.desc[0].0);
    // B's name for the gift is gone; A now owns it.
    assert_eq!(g.ipc.queued(g.id(B), gift), None);
    assert_eq!(g.ipc.queued(g.id(A), moved), Some(0));
    g.audit();

    // 2. A -> B over the send-once right, handing back a send right to the moved port.
    let t = g.send(
        A,
        (so, MOVE_SEND_ONCE),
        (0, 0),
        200,
        Some(&[Desc {
            name: moved,
            disp: MAKE_SEND,
        }]),
        b"pong",
        0,
        0,
    );
    ok(log.step(A, "reply pong", t));
    let t = g.send(A, (so, MOVE_SEND_ONCE), (0, 0), 201, None, b"", 0, 0);
    assert_eq!(
        log.step(A, "reuse send-once", t),
        Trap::Return(SEND_INVALID_DEST.into())
    );
    let t = g.recv(B, reply, R, 0, 0);
    ok(log.step(B, "receive", t));
    let m = got(&g, B);
    log.msg(B, &m);
    assert_eq!(
        (m.remote, m.local, m.id, m.data.as_slice()),
        (0, reply, 200, &b"pong"[..])
    );
    assert_eq!(m.desc[0].1, PORT_SEND);
    let back = m.desc[0].0;
    g.audit();

    // 3. B uses the right it was given; A receives on the moved port.
    let t = g.send(
        B,
        (back, COPY_SEND),
        (0, 0),
        300,
        None,
        b"via moved port",
        0,
        0,
    );
    ok(log.step(B, "send on given right", t));
    let t = g.recv(A, moved, R, 0, 0);
    ok(log.step(A, "receive", t));
    let m = got(&g, A);
    log.msg(A, &m);
    assert_eq!((m.id, m.data.as_slice()), (300, &b"via moved port\0\0"[..]));

    // 4. RPC in one call: B sends and then waits for the reply on `reply`.
    let mut b = [0u8; MAX_SEND];
    let n = encode_send(
        &mut b,
        (boot, COPY_SEND),
        (reply, MAKE_SEND_ONCE),
        400,
        None,
        b"rpc",
    );
    g.put(B, BUF, &b[..n]);
    let t = g.call(
        B,
        TRAP_MACH_MSG,
        &[
            BUF,
            u64::from(SEND_MSG | RCV_MSG),
            n as u64,
            u64::from(R),
            u64::from(reply),
            0,
            0,
        ],
    );
    assert_eq!(log.step(B, "send+receive rpc", t), Trap::Block);
    assert!(!g.ipc.ready(g.id(B), g.now));
    ok(g.recv(A, srv, R, 0, 0));
    let so = got(&g, A).remote;
    ok(g.send(
        A,
        (so, MOVE_SEND_ONCE),
        (0, 0),
        401,
        None,
        b"rpc-reply",
        0,
        0,
    ));
    assert!(g.ipc.ready(g.id(B), g.now));
    let t = g.resume(B);
    ok(log.step(B, "resume", t));
    let m = got(&g, B);
    log.msg(B, &m);
    assert_eq!((m.id, &m.data[..9]), (401, &b"rpc-reply"[..]));
    assert_eq!(
        g.ipc.queued(g.id(A), srv),
        Some(0),
        "the request was not sent twice"
    );
    g.audit();

    // 5. Teardown: both tasks exit; nothing is left.
    g.ipc.destroy_task(g.id(A));
    g.ipc.destroy_task(g.id(B));
    g.audit();
    assert_eq!((g.ipc.live_ports(), g.ipc.live_kmsgs()), (0, 0));

    let json = format!(
        "{{\n  \"v\": 0,\n  \"note\": \"F04 host round trip (tests/roundtrip.rs): trap results and decoded receive buffers. Regenerate only with TIROL_WRITE_VECTOR=1 and say why in the PR.\",\n  \"steps\": [\n{}  ]\n}}\n",
        log.0.trim_end_matches(",\n").to_string() + "\n"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    let want = std::fs::read_to_string(path)
        .expect("vectors/v0.json (run once with TIROL_WRITE_VECTOR=1)");
    assert_eq!(json, want, "transcript differs from vectors/v0.json");
}

#[test]
fn timeouts_and_wakeups() {
    let mut g = Guest::new(2);
    let p = g.ret(A, TRAP_REPLY_PORT, &[]);
    let s = g.ipc.insert_send(g.id(A), p, g.id(B)).unwrap();
    // Empty queue, zero timeout: fails at once.
    assert_eq!(
        g.recv(A, p, R, RCV_TIMEOUT, 0),
        Trap::Return(RCV_TIMED_OUT.into())
    );
    // With a deadline: parks, not ready before it, times out after.
    assert_eq!(g.recv(A, p, R, RCV_TIMEOUT, 5), Trap::Block);
    g.now = 4;
    assert!(!g.ipc.ready(g.id(A), g.now));
    g.now = 5;
    assert!(g.ipc.ready(g.id(A), g.now));
    assert_eq!(g.resume(A), Trap::Return(RCV_TIMED_OUT.into()));
    assert!(!g.ipc.parked(g.id(A)));
    // Full queue: SEND_TIMEOUT 0 fails; without a timeout the sender parks and is woken
    // once A makes room; its message then lands exactly once.
    for _ in 0..QLIMIT_DEFAULT {
        ok(g.send(B, (s, COPY_SEND), (0, 0), 1, None, b"", 0, 0));
    }
    assert_eq!(
        g.send(B, (s, COPY_SEND), (0, 0), 1, None, b"", SEND_TIMEOUT, 0),
        Trap::Return(SEND_TIMED_OUT.into())
    );
    assert_eq!(
        g.send(B, (s, COPY_SEND), (0, 0), 2, None, b"late", 0, 0),
        Trap::Block
    );
    assert!(!g.ipc.ready(g.id(B), g.now));
    ok(g.recv(A, p, R, 0, 0));
    assert!(g.ipc.ready(g.id(B), g.now));
    ok(g.resume(B));
    assert_eq!(g.ipc.queued(g.id(A), p), Some(QLIMIT_DEFAULT));
    // Receiver parked on a port that is then destroyed (by another thread of A, done
    // here through the model) wakes with RCV_PORT_DIED.
    let q = g.ret(A, TRAP_REPLY_PORT, &[]);
    assert_eq!(g.recv(A, q, R, 0, 0), Trap::Block);
    assert_eq!(g.ipc.mod_refs(g.id(A), q, RIGHT_RECEIVE, -1), KERN_SUCCESS);
    assert!(g.ipc.ready(g.id(A), g.now));
    assert_eq!(g.resume(A), Trap::Return(RCV_PORT_DIED.into()));
    // Sender parked on a full queue whose port dies gets SEND_INVALID_DEST on retry.
    assert_eq!(
        g.send(B, (s, COPY_SEND), (0, 0), 3, None, b"", 0, 0),
        Trap::Block
    );
    assert_eq!(g.ipc.mod_refs(g.id(A), p, RIGHT_RECEIVE, -1), KERN_SUCCESS);
    assert!(g.ipc.ready(g.id(B), g.now));
    assert_eq!(g.resume(B), Trap::Return(SEND_INVALID_DEST.into()));
    g.audit();
    assert_eq!(g.ipc.live_kmsgs(), 0);
}

#[test]
fn user_memory_faults() {
    let mut g = Guest::new(2);
    let p = g.ret(A, TRAP_REPLY_PORT, &[]);
    let s = g.ipc.insert_send(g.id(A), p, g.id(B)).unwrap();
    let r = g.ret(B, TRAP_REPLY_PORT, &[]);
    // Send from unmapped memory: nothing moves.
    let t = g.call(
        B,
        TRAP_MACH_MSG,
        &[UNMAPPED, u64::from(SEND_MSG), 32, 0, 0, 0, 0],
    );
    assert_eq!(t, Trap::Return(SEND_INVALID_DATA.into()));
    // Size checks happen before the copy.
    let t = g.call(
        B,
        TRAP_MACH_MSG,
        &[BUF, u64::from(SEND_MSG), 20, 0, 0, 0, 0],
    );
    assert_eq!(t, Trap::Return(SEND_MSG_TOO_SMALL.into()));
    let t = g.call(
        B,
        TRAP_MACH_MSG,
        &[BUF, u64::from(SEND_MSG), 26, 0, 0, 0, 0],
    );
    assert_eq!(t, Trap::Return(SEND_MSG_TOO_SMALL.into()));
    let t = g.call(
        B,
        TRAP_MACH_MSG,
        &[BUF, u64::from(SEND_MSG), MAX_SEND as u64 + 4, 0, 0, 0, 0],
    );
    assert_eq!(t, Trap::Return(SEND_TOO_LARGE.into()));
    ok(g.send(
        B,
        (s, COPY_SEND),
        (r, MAKE_SEND_ONCE),
        9,
        None,
        b"data",
        0,
        0,
    ));
    g.audit();
    // Receive into a read-only page or unmapped memory fails and keeps the message.
    let names = g.ipc.live_names(g.id(A));
    for va in [RO, UNMAPPED] {
        let t = g.call(
            A,
            TRAP_MACH_MSG,
            &[va, u64::from(RCV_MSG), 0, u64::from(R), u64::from(p), 0, 0],
        );
        assert_eq!(t, Trap::Return(RCV_INVALID_DATA.into()));
        assert_eq!(
            (g.ipc.queued(g.id(A), p), g.ipc.live_names(g.id(A))),
            (Some(1), names)
        );
        g.audit();
    }
    // Buffer too small: the message is dequeued and destroyed (XNU without RCV_LARGE),
    // and its send-once right with it.
    assert_eq!(g.recv(A, p, 24, 0, 0), Trap::Return(RCV_TOO_LARGE.into()));
    assert_eq!((g.ipc.queued(g.id(A), p), g.ipc.live_kmsgs()), (Some(0), 0));
    g.audit();
    // Bad headers from user memory.
    let mut b = [0u8; MAX_SEND];
    let n = encode_send(&mut b, (s, COPY_SEND), (0, 0), 1, None, b"");
    let cases = [
        (
            0usize,
            0x0000_0053u32,
            Trap::Return(SEND_INVALID_HEADER.into()),
        ), // stray bit
        (0, 0x0000_0010, Trap::Return(SEND_INVALID_HEADER.into())), // MOVE_RECEIVE as remote
        (0, 0x0000_1013, Trap::Return(SEND_INVALID_HEADER.into())), // MOVE_RECEIVE as reply
        (12, 0x1234, Trap::Return(SEND_INVALID_HEADER.into())),     // reply name, no disposition
        (0, 0x0012_0013, Trap::Return(SEND_INVALID_VOUCHER.into())), // MOVE_SEND_ONCE voucher
        (0, 0x0013_0013, Trap::Unsupported(Unsup::Voucher)),        // a real voucher right
        (8, 0x7777, Trap::Return(SEND_INVALID_DEST.into())),        // unknown name
        (8, 0, Trap::Return(SEND_INVALID_DEST.into())),             // MACH_PORT_NULL
    ];
    let voucher_name = |m: &mut [u8; MAX_SEND]| m[16..20].copy_from_slice(&0x5555u32.to_le_bytes());
    for (off, val, want) in cases {
        let mut m = b;
        voucher_name(&mut m);
        m[off..off + 4].copy_from_slice(&val.to_le_bytes());
        g.put(B, BUF, &m[..n]);
        let t = g.call(
            B,
            TRAP_MACH_MSG,
            &[BUF, u64::from(SEND_MSG), n as u64, 0, 0, 0, 0],
        );
        assert_eq!(t, want, "patch {off}={val:#x}");
        g.audit();
    }
    // With voucher disposition 0 the voucher field is not a right: XNU hands it to the
    // receiver unchanged.
    let mut m = b;
    voucher_name(&mut m);
    g.put(B, BUF, &m[..n]);
    ok(g.call(
        B,
        TRAP_MACH_MSG,
        &[BUF, u64::from(SEND_MSG), n as u64, 0, 0, 0, 0],
    ));
    ok(g.recv(A, p, R, 0, 0));
    assert_eq!(u32_at(&g.get(A, BUF, 24), 16), 0x5555);
    g.audit();
}

#[test]
fn traps_are_scoped_to_the_caller() {
    let mut g = Guest::new(2);
    let me_b = g.ret(B, TRAP_TASK_SELF, &[]);
    assert_ne!(me_b, PORT_NULL);
    assert_eq!(g.ret(B, TRAP_TASK_SELF, &[]), me_b);
    let p = g.ret(B, TRAP_REPLY_PORT, &[]);
    // Give B a send right to A's task port: it still cannot act on A's space with it.
    let me_a = g.ret(A, TRAP_TASK_SELF, &[]);
    let a_task = g.ipc.insert_send(g.id(A), me_a, g.id(B)).unwrap();
    let a_port = g.ret(A, TRAP_REPLY_PORT, &[]);
    assert_eq!(
        g.ret(
            B,
            TRAP_PORT_MOD_REFS,
            &[a_task.into(), a_port.into(), RIGHT_RECEIVE.into(), u64::MAX]
        ),
        SEND_INVALID_DEST
    );
    assert_eq!(
        g.ret(B, TRAP_PORT_DEALLOCATE, &[a_task.into(), a_port.into()]),
        SEND_INVALID_DEST
    );
    assert_eq!(g.ipc.queued(g.id(A), a_port), Some(0), "A's port untouched");
    // A bogus target name is also refused.
    assert_eq!(
        g.ret(B, TRAP_PORT_DEALLOCATE, &[0x7777, p.into()]),
        SEND_INVALID_DEST
    );
    // On its own space B's calls work; mod_refs takes a signed 32-bit delta.
    assert_eq!(
        g.ret(
            B,
            TRAP_PORT_MOD_REFS,
            &[me_b.into(), p.into(), RIGHT_SEND.into(), 1]
        ),
        KERN_INVALID_RIGHT
    );
    assert_eq!(
        g.ret(
            B,
            TRAP_PORT_MOD_REFS,
            &[
                me_b.into(),
                p.into(),
                RIGHT_RECEIVE.into(),
                u64::from(u32::MAX)
            ]
        ),
        KERN_SUCCESS
    );
    assert_eq!(
        g.ret(B, TRAP_PORT_DEALLOCATE, &[me_b.into(), p.into()]),
        KERN_INVALID_NAME
    );
    g.audit();
}

#[test]
fn unsupported_is_reported_and_changes_nothing() {
    let mut g = Guest::new(1);
    let p = g.ret(A, TRAP_REPLY_PORT, &[]);
    let names = g.ipc.live_names(g.id(A));
    let pr = &g.procs[A];
    let mut call = |x16: u64, a: [u64; 8]| g.ipc.trap(pr.id, &pr.space, &mut g.mem, x16, &a, 0);
    assert_eq!(call(x16(99), [0; 8]), Trap::Unsupported(Unsup::Trap(99)));
    assert_eq!(
        call(x16(47), [0; 8]),
        Trap::Unsupported(Unsup::Trap(47)),
        "mach_msg2 is not v0"
    );
    assert_eq!(
        call(4, [0; 8]),
        Trap::Unsupported(Unsup::Selector),
        "BSD numbers are not Mach traps"
    );
    assert_eq!(call(0, [0; 8]), Trap::Unsupported(Unsup::Selector));
    let opt = u64::from(RCV_MSG | 0x400);
    assert_eq!(
        call(x16(31), [BUF, opt, 0, u64::from(R), u64::from(p), 0, 0, 0]),
        Trap::Unsupported(Unsup::MsgOption)
    );
    let me = g.ret(A, TRAP_TASK_SELF, &[]);
    let t = g.send(A, (me, COPY_SEND), (p, MAKE_SEND), 3400, None, b"", 0, 0);
    assert_eq!(
        t,
        Trap::Unsupported(Unsup::KobjectMsg),
        "task-port MIG is F05"
    );
    assert_eq!(g.ipc.live_names(g.id(A)), names + 1);
    assert_eq!(g.ipc.live_kmsgs(), 0);
    g.audit();
    // Names in T0 UNSUPPORTED lines match [0-9a-z_]{1,32}.
    for u in [
        Unsup::Trap(99),
        Unsup::Selector,
        Unsup::KobjectMsg,
        Unsup::MsgOption,
    ] {
        let s = u.to_string();
        assert!(
            !s.is_empty()
                && s.len() <= 32
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'),
            "{s}"
        );
    }
}

#[test]
fn raising_limit_wakes_blocked_sender() {
    let mut g = Guest::new(2);
    let p = g.ret(A, TRAP_REPLY_PORT, &[]);
    let s = g.ipc.insert_send(g.id(A), p, g.id(B)).unwrap();
    assert_eq!(g.ipc.set_queue_limit(g.id(A), p, 1), KERN_SUCCESS);
    ok(g.send(B, (s, COPY_SEND), (0, 0), 1, None, b"one!", 0, 0));
    assert_eq!(
        g.send(B, (s, COPY_SEND), (0, 0), 2, None, b"two!", 0, 0),
        Trap::Block
    );
    assert!(!g.ipc.ready(g.id(B), g.now));
    assert_eq!(g.ipc.set_queue_limit(g.id(A), p, 2), KERN_SUCCESS);
    assert!(g.ipc.ready(g.id(B), g.now));
    ok(g.resume(B));
    assert_eq!(g.ipc.queued(g.id(A), p), Some(2));
    g.audit();
}
