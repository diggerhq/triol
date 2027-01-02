//! Targeted state-machine cases on the model. `audit()` runs after every step.
mod common;
use common::*;
use tirol_mach::abi::*;
use tirol_mach::msg::Desc;
use tirol_mach::*;

fn two() -> (Ipc, TaskId, TaskId) {
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    (ipc, a, b)
}

#[track_caller]
fn ok(ipc: &Ipc) {
    ipc.audit().unwrap();
}

#[test]
fn names_are_per_task_and_never_cross() {
    let (mut ipc, a, b) = two();
    let pa = ipc.alloc_receive(a).unwrap();
    // B has no entry under A's name.
    assert_eq!(
        send(&mut ipc, b, (pa, MAKE_SEND), (0, 0), None, b"x"),
        Err(MsgErr::Ret(SEND_INVALID_DEST))
    );
    assert_eq!(
        recv(&mut ipc, b, pa).unwrap_err(),
        MsgErr::Ret(RCV_INVALID_NAME)
    );
    assert_eq!(ipc.deallocate(b, pa), KERN_INVALID_NAME);
    assert_eq!(ipc.mod_refs(b, pa, RIGHT_RECEIVE, -1), KERN_INVALID_NAME);
    ok(&ipc);
    // The same number in B names B's own port, not A's.
    let pb = ipc.alloc_receive(b).unwrap();
    assert_eq!(pa, pb, "both spaces hand out the same first name");
    send(&mut ipc, b, (pb, MAKE_SEND), (0, 0), None, b"mine").unwrap();
    assert_eq!(ipc.queued(a, pa), Some(0));
    assert_eq!(ipc.queued(b, pb), Some(1));
    ok(&ipc);
}

#[test]
fn stale_name_after_reuse_is_invalid() {
    let (mut ipc, a, _) = two();
    let n1 = ipc.alloc_receive(a).unwrap();
    assert_eq!(ipc.mod_refs(a, n1, RIGHT_RECEIVE, -1), KERN_SUCCESS);
    let n2 = ipc.alloc_receive(a).unwrap();
    assert_eq!(n1 >> 8, n2 >> 8, "slot reused");
    assert_ne!(n1, n2, "generation changed");
    assert_eq!(ipc.mod_refs(a, n1, RIGHT_RECEIVE, -1), KERN_INVALID_NAME);
    assert_eq!(ipc.queued(a, n2), Some(0));
    ok(&ipc);
}

#[test]
fn transfer_send_receive_and_send_once() {
    let (mut ipc, a, b) = two();
    let srv = ipc.alloc_receive(a).unwrap();
    let boot = ipc.insert_send(a, srv, b).unwrap();
    let reply = ipc.alloc_receive(b).unwrap();
    let gift = ipc.alloc_receive(b).unwrap();
    ok(&ipc);
    send(
        &mut ipc,
        b,
        (boot, COPY_SEND),
        (reply, MAKE_SEND_ONCE),
        Some(&[
            Desc {
                name: gift,
                disp: MOVE_RECEIVE,
            },
            Desc {
                name: reply,
                disp: MAKE_SEND,
            },
        ]),
        b"ping",
    )
    .unwrap();
    ok(&ipc);
    // The gift's receive right left B; B's name for it is gone.
    assert_eq!(ipc.queued(b, gift), None);
    let g = recv(&mut ipc, a, srv).unwrap();
    ok(&ipc);
    assert_eq!(
        g.bits,
        u32::from(PORT_SEND_ONCE) | (u32::from(PORT_SEND) << 8) | BITS_COMPLEX
    );
    assert_eq!(g.local, srv);
    assert_eq!(g.desc[0].1, PORT_RECEIVE);
    assert_eq!(g.desc[1].1, PORT_SEND);
    assert_eq!(g.data, b"ping");
    assert_eq!(g.trailer, (0, 8));
    let (so, moved, back) = (g.remote, g.desc[0].0, g.desc[1].0);
    assert_eq!(
        ipc.queued(a, moved),
        Some(0),
        "A now holds the moved receive right"
    );
    // Reply through the send-once right: it is consumed.
    send(&mut ipc, a, (so, MOVE_SEND_ONCE), (0, 0), None, b"pong").unwrap();
    assert_eq!(
        send(&mut ipc, a, (so, MOVE_SEND_ONCE), (0, 0), None, b"again"),
        Err(MsgErr::Ret(SEND_INVALID_DEST))
    );
    let r = recv(&mut ipc, b, reply).unwrap();
    assert_eq!(
        (r.remote, r.local, r.bits),
        (0, reply, u32::from(PORT_SEND_ONCE) << 8)
    );
    // The send right A got for B's reply port also works, and merges on copy.
    send(&mut ipc, a, (back, COPY_SEND), (0, 0), None, b"1").unwrap();
    send(&mut ipc, a, (back, MOVE_SEND), (0, 0), None, b"2").unwrap();
    assert_eq!(
        ipc.deallocate(a, back),
        KERN_INVALID_NAME,
        "MOVE_SEND of the only uref freed the name"
    );
    ok(&ipc);
    ipc.destroy_task(a);
    ipc.destroy_task(b);
    assert_eq!((ipc.live_ports(), ipc.live_kmsgs()), (0, 0));
    ok(&ipc);
}

#[test]
fn send_rights_merge_and_urefs() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let n1 = ipc.insert_send(a, p, b).unwrap();
    let n2 = ipc.insert_send(a, p, b).unwrap();
    assert_eq!(n1, n2, "one name per port");
    assert_eq!(
        ipc.live_names(b),
        1,
        "the task port gets no name until task_self"
    );
    ok(&ipc);
    assert_eq!(ipc.mod_refs(b, n1, RIGHT_SEND, 3), KERN_SUCCESS);
    assert_eq!(ipc.mod_refs(b, n1, RIGHT_SEND, -6), KERN_INVALID_VALUE);
    assert_eq!(
        ipc.mod_refs(b, n1, RIGHT_SEND, i32::from(u16::MAX)),
        KERN_UREFS_OVERFLOW
    );
    assert_eq!(ipc.mod_refs(b, n1, RIGHT_RECEIVE, -1), KERN_INVALID_RIGHT);
    assert_eq!(ipc.mod_refs(b, n1, RIGHT_PORT_SET, 0), KERN_INVALID_RIGHT);
    assert_eq!(ipc.mod_refs(b, n1, 9, 0), KERN_INVALID_VALUE);
    assert_eq!(ipc.mod_refs(b, n1, RIGHT_SEND, -5), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(b, n1), KERN_INVALID_NAME);
    // Receive-only names cannot be deallocated.
    assert_eq!(ipc.deallocate(a, p), KERN_INVALID_RIGHT);
    assert_eq!(ipc.mod_refs(a, p, RIGHT_RECEIVE, 1), KERN_INVALID_VALUE);
    assert_eq!(ipc.mod_refs(a, p, RIGHT_RECEIVE, 0), KERN_SUCCESS);
    ok(&ipc);
}

#[test]
fn full_queue_refuses_and_keeps_rights() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let r = ipc.alloc_receive(b).unwrap();
    for i in 0..QLIMIT_DEFAULT {
        send(
            &mut ipc,
            b,
            (s, COPY_SEND),
            (r, MAKE_SEND_ONCE),
            None,
            &[i as u8],
        )
        .unwrap();
    }
    ok(&ipc);
    let before = ipc.live_names(b);
    let gift = ipc.alloc_receive(b).unwrap();
    let e = send(
        &mut ipc,
        b,
        (s, MOVE_SEND),
        (r, MAKE_SEND_ONCE),
        Some(&[Desc {
            name: gift,
            disp: MOVE_RECEIVE,
        }]),
        b"6th",
    );
    assert!(matches!(e, Err(MsgErr::Wait(_))), "{e:?}");
    // Nothing moved: the send right and the gift's receive right are still B's.
    assert_eq!(ipc.live_names(b), before + 1);
    assert_eq!(ipc.queued(b, gift), Some(0));
    assert_eq!(ipc.mod_refs(b, s, RIGHT_SEND, 0), KERN_SUCCESS);
    ok(&ipc);
    // FIFO order, then room again.
    assert_eq!(recv(&mut ipc, a, p).unwrap().data, [0, 0, 0, 0]);
    send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"ok").unwrap();
    assert_eq!(ipc.queued(a, p), Some(QLIMIT_DEFAULT));
    ok(&ipc);
}

#[test]
fn destroyed_port_makes_dead_names_and_frees_queue() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let r = ipc.alloc_receive(b).unwrap();
    let carried = ipc.alloc_receive(b).unwrap();
    // A queued message holds a send-once right to B's reply port and a receive right.
    send(
        &mut ipc,
        b,
        (s, COPY_SEND),
        (r, MAKE_SEND_ONCE),
        Some(&[Desc {
            name: carried,
            disp: MOVE_RECEIVE,
        }]),
        b"q",
    )
    .unwrap();
    let ports = ipc.live_ports();
    ok(&ipc);
    assert_eq!(ipc.mod_refs(a, p, RIGHT_RECEIVE, -1), KERN_SUCCESS);
    ok(&ipc);
    // The queued message died with its rights: the carried port is destroyed too.
    assert_eq!(ipc.live_kmsgs(), 0);
    assert_eq!(
        ipc.live_ports(),
        ports - 2,
        "p and the carried port are both freed"
    );
    // B's send name is now a dead name.
    assert_eq!(
        send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"x"),
        Err(MsgErr::Ret(SEND_INVALID_DEST))
    );
    assert_eq!(ipc.mod_refs(b, s, RIGHT_DEAD_NAME, 0), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(b, s), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(b, s), KERN_INVALID_NAME);
    ok(&ipc);
}

#[test]
fn failed_transfer_rolls_back_every_right() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let r = ipc.alloc_receive(b).unwrap();
    let g1 = ipc.alloc_receive(b).unwrap();
    let set = ipc.alloc_set(b).unwrap();
    assert_eq!(ipc.change_member(b, g1, set, true), 0);
    let names = ipc.live_names(b);
    let ports = ipc.live_ports();
    // Header rights and the first descriptor copy in, then the second descriptor fails.
    let bad = [
        Desc {
            name: g1,
            disp: MOVE_RECEIVE,
        },
        Desc {
            name: 0x7777,
            disp: COPY_SEND,
        },
    ];
    assert_eq!(
        send(
            &mut ipc,
            b,
            (s, MOVE_SEND),
            (r, MAKE_SEND_ONCE),
            Some(&bad),
            b"x"
        ),
        Err(MsgErr::Ret(SEND_INVALID_RIGHT))
    );
    ok(&ipc);
    assert_eq!(ipc.live_names(b), names);
    assert_eq!(ipc.live_ports(), ports);
    assert_eq!(
        ipc.queued(b, g1),
        Some(0),
        "receive right restored under the same name"
    );
    assert_eq!(
        ipc.mod_refs(b, s, RIGHT_SEND, 0),
        KERN_SUCCESS,
        "moved send right restored"
    );
    assert_eq!(ipc.live_kmsgs(), 0);
    assert_eq!(ipc.change_member(b, g1, set, false), KERN_SUCCESS);
    // Moving the same single right twice fails as a whole.
    let twice = [
        Desc {
            name: s,
            disp: MOVE_SEND,
        },
        Desc {
            name: s,
            disp: MOVE_SEND,
        },
    ];
    assert_eq!(
        send(&mut ipc, b, (r, MAKE_SEND), (0, 0), Some(&twice), b""),
        Err(MsgErr::Ret(SEND_INVALID_RIGHT))
    );
    assert_eq!(ipc.mod_refs(b, s, RIGHT_SEND, 0), KERN_SUCCESS);
    // Bad reply name.
    assert_eq!(
        send(
            &mut ipc,
            b,
            (s, COPY_SEND),
            (0x4242, MAKE_SEND_ONCE),
            None,
            b""
        ),
        Err(MsgErr::Ret(SEND_INVALID_REPLY))
    );
    // Disposition the right does not allow (MAKE_SEND needs the receive right).
    assert_eq!(
        send(&mut ipc, b, (s, MAKE_SEND), (0, 0), None, b""),
        Err(MsgErr::Ret(SEND_INVALID_DEST))
    );
    // A receive right cannot go into its own queue (directly or through a chain).
    assert_eq!(
        send(
            &mut ipc,
            b,
            (r, MAKE_SEND),
            (0, 0),
            Some(&[Desc {
                name: r,
                disp: MOVE_RECEIVE
            }]),
            b""
        ),
        Err(MsgErr::Ret(SEND_INVALID_RIGHT))
    );
    send(
        &mut ipc,
        b,
        (r, MAKE_SEND),
        (0, 0),
        Some(&[Desc {
            name: g1,
            disp: MOVE_RECEIVE,
        }]),
        b"",
    )
    .unwrap();
    ok(&ipc);
    // Sending to a kernel object (task port) is F05's and stays unsupported; nothing moves.
    let me = ipc.task_self(b).unwrap();
    assert_eq!(
        ipc.task_self(b),
        Some(me),
        "second task_self merges into the same name"
    );
    ok(&ipc);
    assert_eq!(
        send(&mut ipc, b, (me, COPY_SEND), (r, MAKE_SEND_ONCE), None, b""),
        Err(MsgErr::Unsupported(Unsup::KobjectMsg))
    );
    assert_eq!(ipc.live_kmsgs(), 1);
    ok(&ipc);
}

#[test]
fn circular_chain_rejected() {
    let (mut ipc, a, _) = two();
    let x = ipc.alloc_receive(a).unwrap();
    let y = ipc.alloc_receive(a).unwrap();
    assert_eq!(ipc.mod_refs(a, y, RIGHT_SEND, 0), KERN_INVALID_RIGHT);
    let ys = ipc.insert_send(a, y, a).unwrap();
    assert_eq!(ys, y, "send right merges into the receive name");
    send(
        &mut ipc,
        a,
        (x, MAKE_SEND),
        (0, 0),
        Some(&[Desc {
            name: y,
            disp: MOVE_RECEIVE,
        }]),
        b"",
    )
    .unwrap();
    // y is in transit inside x's queue; moving x into y's queue would make a loop.
    let e = send(
        &mut ipc,
        a,
        (ys, COPY_SEND),
        (0, 0),
        Some(&[Desc {
            name: x,
            disp: MOVE_RECEIVE,
        }]),
        b"",
    );
    assert_eq!(e, Err(MsgErr::Ret(SEND_INVALID_RIGHT)));
    assert_eq!(ipc.queued(a, x), Some(1), "x unchanged");
    ok(&ipc);
    ipc.destroy_task(a);
    assert_eq!(
        (ipc.live_ports(), ipc.live_kmsgs()),
        (1, 0),
        "only B's task port remains"
    );
    ok(&ipc);
}

#[test]
fn receive_too_small_destroys_message_and_rights() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let c = ipc.alloc_receive(b).unwrap();
    send(
        &mut ipc,
        b,
        (s, COPY_SEND),
        (0, 0),
        Some(&[Desc {
            name: c,
            disp: MOVE_RECEIVE,
        }]),
        b"0123456789abcdef",
    )
    .unwrap();
    let ports = ipc.live_ports();
    let e = ipc.receive(a, p, 24, &mut |_| panic!("nothing written"));
    assert_eq!(e, Err(MsgErr::Ret(RCV_TOO_LARGE)));
    assert_eq!((ipc.live_kmsgs(), ipc.live_ports()), (0, ports - 1));
    ok(&ipc);
}

#[test]
fn failed_copyout_keeps_message_queued() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let r = ipc.alloc_receive(b).unwrap();
    send(&mut ipc, b, (s, COPY_SEND), (r, MAKE_SEND_ONCE), None, b"x").unwrap();
    let names = ipc.live_names(a);
    assert_eq!(
        ipc.receive(a, p, 1000, &mut |_| false),
        Err(MsgErr::Ret(RCV_INVALID_DATA))
    );
    assert_eq!((ipc.live_names(a), ipc.queued(a, p)), (names, Some(1)));
    ok(&ipc);
    assert_eq!(recv(&mut ipc, a, p).unwrap().data, b"x\0\0\0");
    ok(&ipc);
}

#[test]
fn receiver_name_table_full() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    let r = ipc.alloc_receive(b).unwrap();
    send(&mut ipc, b, (s, COPY_SEND), (r, MAKE_SEND_ONCE), None, b"x").unwrap();
    while ipc.alloc_receive(a).is_some() {}
    assert_eq!(
        recv(&mut ipc, a, p).unwrap_err(),
        MsgErr::Ret(RCV_HEADER_ERROR | MSG_IPC_SPACE)
    );
    assert_eq!(ipc.queued(a, p), Some(1));
    ok(&ipc);
}

#[test]
fn task_teardown_releases_everything() {
    let mut ipc = Ipc::new();
    let ts: Vec<_> = (0..3).map(|_| ipc.create_task().unwrap()).collect();
    let p0 = ipc.alloc_receive(ts[0]).unwrap();
    let s1 = ipc.insert_send(ts[0], p0, ts[1]).unwrap();
    let r1 = ipc.alloc_receive(ts[1]).unwrap();
    let s2 = ipc.insert_send(ts[1], r1, ts[2]).unwrap();
    send(
        &mut ipc,
        ts[1],
        (s1, COPY_SEND),
        (r1, MAKE_SEND_ONCE),
        None,
        b"a",
    )
    .unwrap();
    send(&mut ipc, ts[2], (s2, COPY_SEND), (0, 0), None, b"b").unwrap();
    ok(&ipc);
    ipc.destroy_task(ts[1]);
    ok(&ipc);
    // T2's send right to T1's port is now dead; T0 still holds a queued message whose
    // send-once right points at the dead port.
    assert_eq!(
        send(&mut ipc, ts[2], (s2, COPY_SEND), (0, 0), None, b"c"),
        Err(MsgErr::Ret(SEND_INVALID_DEST))
    );
    let g = recv(&mut ipc, ts[0], p0).unwrap();
    assert_eq!(
        g.remote, PORT_DEAD,
        "right to a dead port arrives as MACH_PORT_DEAD"
    );
    ok(&ipc);
    ipc.destroy_task(ts[0]);
    ipc.destroy_task(ts[2]);
    assert_eq!((ipc.live_ports(), ipc.live_kmsgs()), (0, 0));
    ok(&ipc);
}

#[test]
fn destroy_whole_name_and_preserve_foreign_dead_refs() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    for _ in 0..3 {
        assert_eq!(ipc.insert_send(a, p, a), Some(p));
        assert_eq!(ipc.insert_send(a, p, b), Some(s));
    }
    send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"queued").unwrap();
    assert_eq!(ipc.destroy_name(a, p), KERN_SUCCESS);
    assert_eq!(ipc.live_kmsgs(), 0);
    assert_eq!(ipc.destroy_name(a, p), KERN_INVALID_NAME);
    assert_eq!(ipc.mod_refs(b, s, RIGHT_DEAD_NAME, -3), KERN_SUCCESS);
    assert_eq!(ipc.destroy_name(b, s), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(b, s), KERN_INVALID_NAME);
    let next = ipc.alloc_receive(a).unwrap();
    assert_ne!(p, next);
    assert_eq!(ipc.destroy_name(a, p), KERN_INVALID_NAME);
    assert_eq!(ipc.queued(a, next), Some(0));
    ok(&ipc);
}

#[test]
fn destroying_send_and_once_names_leaves_receiver_alive() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    assert_eq!(ipc.insert_send(a, p, b), Some(s));
    let reply = ipc.alloc_receive(b).unwrap();
    send(
        &mut ipc,
        b,
        (s, COPY_SEND),
        (reply, MAKE_SEND_ONCE),
        None,
        b"",
    )
    .unwrap();
    let once = recv(&mut ipc, a, p).unwrap().remote;
    assert_eq!(ipc.destroy_name(a, once), KERN_SUCCESS);
    assert_eq!(ipc.destroy_name(b, s), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(b, s), KERN_INVALID_NAME);
    assert_eq!(ipc.queued(a, p), Some(0));
    assert_eq!(ipc.queued(b, reply), Some(0));
    ok(&ipc);
}

#[test]
fn set_memberships_follow_local_receive_rights() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let x = ipc.alloc_set(a).unwrap();
    let y = ipc.alloc_set(a).unwrap();
    let q = ipc.insert_send(a, p, b).unwrap();
    let z = ipc.alloc_set(b).unwrap();
    assert_eq!(ipc.change_member(b, q, z, true), KERN_INVALID_RIGHT);
    assert_eq!(ipc.change_member(a, p, p, true), KERN_INVALID_RIGHT);
    assert_eq!(
        ipc.change_member(a, p, PORT_NULL, false),
        KERN_INVALID_RIGHT
    );
    assert_eq!(ipc.insert_send(a, x, b), None);
    assert_eq!(ipc.change_member(a, p, x, false), KERN_NOT_IN_SET);
    assert_eq!(ipc.change_member(a, p, x, true), 0);
    assert_eq!(ipc.change_member(a, p, y, true), 0);
    assert_eq!(ipc.change_member(a, p, x, true), KERN_ALREADY_IN_SET);
    assert_eq!(ipc.change_member(a, p, x, false), 0);
    assert_eq!(ipc.change_member(a, p, x, false), KERN_NOT_IN_SET);
    assert_eq!(ipc.change_member(a, p, y, true), KERN_ALREADY_IN_SET);
    ok(&ipc);
    assert_eq!(ipc.mod_refs(a, y, RIGHT_PORT_SET, -1), 0);
    let fresh = ipc.alloc_set(a).unwrap();
    assert_ne!(fresh, y);
    assert_eq!(ipc.change_member(a, p, y, true), KERN_INVALID_NAME);
    assert_eq!(ipc.change_member(a, p, fresh, false), KERN_NOT_IN_SET);
    assert_eq!(ipc.change_member(a, p, fresh, true), 0);
    assert_eq!(ipc.destroy_name(a, p), 0);
    ok(&ipc);
    ipc.destroy_task(a);
    ipc.destroy_task(b);
    ok(&ipc);
}

#[test]
fn moving_receive_removes_membership_even_when_send_name_survives() {
    let (mut ipc, t, _) = two();
    let p = ipc.alloc_receive(t).unwrap();
    let dest = ipc.alloc_receive(t).unwrap();
    let set = ipc.alloc_set(t).unwrap();
    assert_eq!(ipc.insert_send(t, p, t), Some(p));
    assert_eq!(ipc.change_member(t, p, set, true), 0);
    send(
        &mut ipc,
        t,
        (dest, MAKE_SEND),
        (0, 0),
        Some(&[Desc {
            name: p,
            disp: MOVE_RECEIVE,
        }]),
        b"move",
    )
    .unwrap();
    ok(&ipc);
    assert_eq!(recv(&mut ipc, t, dest).unwrap().desc[0].0, p);
    assert_eq!(ipc.change_member(t, p, set, false), KERN_NOT_IN_SET);
    ok(&ipc);
}

#[test]
fn set_status_reports_only_live_members() {
    let (mut ipc, a, b) = two();
    let set = ipc.alloc_set(a).unwrap();
    let p = ipc.alloc_receive(a).unwrap();
    let q = ipc.alloc_receive(a).unwrap();
    let mut names = [0; MAX_NAMES];
    assert_eq!(ipc.set_members(b, set, &mut names), Err(KERN_INVALID_NAME));
    assert_eq!(ipc.set_members(a, p, &mut names), Err(KERN_INVALID_RIGHT));
    assert_eq!(ipc.set_members(a, set, &mut names), Ok(0));
    assert_eq!(ipc.change_member(a, q, set, true), 0);
    assert_eq!(ipc.change_member(a, p, set, true), 0);
    assert_eq!(ipc.set_members(a, set, &mut names), Ok(2));
    assert_eq!(&names[..2], &[p, q]);
    assert_eq!(ipc.destroy_name(a, p), 0);
    let new = ipc.alloc_receive(a).unwrap();
    assert_ne!(new, p);
    assert_eq!(ipc.set_members(a, set, &mut names), Ok(1));
    assert_eq!(names[0], q);
    assert_eq!(ipc.change_member(a, new, set, true), 0);
    assert_eq!(ipc.set_members(a, set, &mut names), Ok(2));
    assert_eq!(names[0], new);
    assert_eq!(ipc.destroy_name(a, set), 0);
    assert_eq!(ipc.set_members(a, set, &mut names), Err(KERN_INVALID_NAME));
    ok(&ipc);
}

#[test]
fn receive_limit_controls_admission_without_losing_queued_messages() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    assert_eq!(ipc.set_queue_limit(b, s, 1), KERN_INVALID_RIGHT);
    assert_eq!(ipc.set_queue_limit(a, p, QLIMIT_MAX), KERN_SUCCESS);
    for i in 0..8 {
        send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, &[i]).unwrap();
    }
    assert_eq!(ipc.set_queue_limit(a, p, 1), KERN_SUCCESS);
    assert_eq!(
        ipc.set_queue_limit(a, p, QLIMIT_MAX + 1),
        KERN_INVALID_VALUE
    );
    for i in 0..8 {
        assert!(matches!(
            send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"x"),
            Err(MsgErr::Wait(_))
        ));
        assert_eq!(recv(&mut ipc, a, p).unwrap().data, [i, 0, 0, 0]);
        ok(&ipc);
    }
    for _ in 0..MAX_KMSGS + 1 {
        send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"x").unwrap();
        assert!(matches!(
            send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"y"),
            Err(MsgErr::Wait(_))
        ));
        recv(&mut ipc, a, p).unwrap();
    }
    assert_eq!(ipc.set_queue_limit(a, p, 0), KERN_SUCCESS);
    assert!(matches!(
        send(&mut ipc, b, (s, COPY_SEND), (0, 0), None, b"x"),
        Err(MsgErr::Wait(_))
    ));
    assert_eq!(ipc.destroy_name(a, p), KERN_SUCCESS);
    assert_eq!(ipc.set_queue_limit(a, p, 1), KERN_INVALID_NAME);
    let q = ipc.alloc_receive(a).unwrap();
    for _ in 0..QLIMIT_DEFAULT {
        send(&mut ipc, a, (q, MAKE_SEND), (0, 0), None, b"x").unwrap();
    }
    ok(&ipc);
}

#[test]
fn make_send_requires_receive_and_reuses_a_full_table() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let s = ipc.insert_send(a, p, b).unwrap();
    assert_eq!(ipc.make_send_local(b, s), KERN_INVALID_RIGHT);
    while ipc.alloc_receive(a).is_some() {}
    assert_eq!(ipc.live_names(a), MAX_NAMES);
    assert_eq!(ipc.make_send_local(a, p), KERN_SUCCESS);
    assert_eq!(ipc.make_send_local(a, p), KERN_SUCCESS);
    ok(&ipc);
    send(&mut ipc, a, (p, MOVE_SEND), (0, 0), None, b"test").unwrap();
    assert_eq!(ipc.deallocate(a, p), KERN_SUCCESS);
    assert_eq!(ipc.deallocate(a, p), KERN_INVALID_RIGHT);
    assert_eq!(recv(&mut ipc, a, p).unwrap().data, b"test");
    ok(&ipc);
}

#[test]
fn space_table_is_local_and_preserves_generations() {
    let (mut ipc, a, b) = two();
    let name = ipc.alloc_receive(a).unwrap();
    let set = ipc.alloc_set(a).unwrap();
    assert_eq!(ipc.make_send_local(a, name), KERN_SUCCESS);
    let mut table = [42; (MAX_NAMES + 1) * 7];
    ipc.space_table(b, &mut table).unwrap();
    assert!(table.iter().all(|&x| x == 0));
    ipc.space_table(a, &mut table).unwrap();
    let i = (name >> 8) as usize * 7;
    let j = (set >> 8) as usize * 7;
    assert_eq!(&table[i..i + 7], &[name, 0, 3 << 16, 1, 0, 0, 0]);
    assert_eq!(&table[j..j + 7], &[set, 0, 8 << 16, 0, 0, 0, 0]);
    assert_eq!(ipc.destroy_name(a, name), KERN_SUCCESS);
    let next = ipc.alloc_receive(a).unwrap();
    assert_ne!(next, name);
    ipc.space_table(a, &mut table).unwrap();
    assert_eq!(&table[i..i + 7], &[next, 0, 2 << 16, 0, 0, 0, 0]);
    ipc.destroy_task(a);
    assert_eq!(ipc.space_table(a, &mut table), Err(KERN_INVALID_NAME));
    ok(&ipc);
}

#[test]
fn strict_guard_blocks_receive_transfer_until_matching_unguard() {
    let (mut ipc, a, b) = two();
    let p = ipc.alloc_receive(a).unwrap();
    let alias = ipc.insert_send(a, p, b).unwrap();
    let dest = ipc.alloc_receive(a).unwrap();
    let desc = [Desc {
        name: p,
        disp: MOVE_RECEIVE,
    }];
    assert_eq!(ipc.guard(a, p, 0), KERN_SUCCESS);
    assert_eq!(ipc.unguard(b, alias, 0), KERN_INVALID_RIGHT);
    assert_eq!(ipc.destruct_guarded(a, p, 0, true), KERN_INVALID_RIGHT);
    assert_eq!(ipc.destroy_name(a, p), KERN_INVALID_RIGHT);
    assert_eq!(
        send(&mut ipc, a, (dest, MAKE_SEND), (0, 0), Some(&desc), &[]),
        Err(MsgErr::Ret(SEND_INVALID_RIGHT))
    );
    assert_eq!(ipc.queued(a, dest), Some(0));
    ok(&ipc);
    assert_eq!(ipc.unguard(a, p, 0), KERN_SUCCESS);
    send(&mut ipc, a, (dest, MAKE_SEND), (0, 0), Some(&desc), &[]).unwrap();
    assert_eq!(ipc.queued(a, dest), Some(1));
    ok(&ipc);
}
