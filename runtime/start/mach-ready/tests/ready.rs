use c05_mach_ready::{Owner, Queue};
use tirol_kevent_ext::{
    abi::*,
    engine::{Outcome::*, Wake},
};
use tirol_mach::{
    abi as m,
    msg::{encode_send, parse_send},
    Ipc, MsgErr, TaskId,
};

type Q = Queue<4, 2>;
const ADD: u16 = EV_ADD | EV_DISPATCH | EV_VANISHED;
const TOKEN: [u32; 8] = [501, 501, 20, 501, 20, 99, 1, 7];

fn change(name: u32, flags: u16) -> Kev {
    Kev {
        ident: name.into(),
        filter: EVFILT_MACHPORT,
        flags: flags | EV_UDATA_SPECIFIC,
        udata: 42,
        ..Kev::default()
    }
}
fn send(ipc: &mut Ipc, t: TaskId, dst: u32, reply: u32) {
    let mut buf = [0; 128];
    let n = encode_send(
        &mut buf,
        (dst, m::COPY_SEND),
        (reply, m::MAKE_SEND_ONCE),
        123,
        None,
        b"ping",
    );
    ipc.send_audited(t, &parse_send(&buf[..n]).unwrap(), TOKEN)
        .unwrap();
}

#[test]
fn only_the_receiving_space_wakes_and_the_handler_owns_copyout() {
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(a).unwrap();
    let reply = ipc.alloc_receive(b).unwrap();
    assert_eq!(port, reply);
    let dst = ipc.insert_send(a, port, b).unwrap();
    let oa = Owner::new(a, [1; 8]);
    let ob = Owner::new(b, TOKEN);
    let mut qa = Q::new(oa, 3).unwrap();
    let mut qb = Q::new(ob, 3).unwrap();
    assert!(qa.bind(ob, &ipc).is_err());
    let mut out = [Kev::default()];
    let mut wakes = Vec::new();
    let mut wb = qb.bind(ob, &ipc).unwrap();
    assert_eq!(
        wb.wait(&[change(dst, ADD)], &mut [], None, 0, &mut |_| {}),
        Err(errno::EINVAL)
    );
    let mut direct = change(port, ADD);
    direct.fflags = MACH_RCV_MSG;
    direct.ext = [4096, 512, 0, 0];
    assert_eq!(
        wb.wait(&[direct], &mut [], None, 0, &mut |_| {}),
        Err(errno::ENOTSUP)
    );
    let Block(timer) = wb
        .wait(&[change(reply, ADD)], &mut out, Some(50), 10, &mut |_| {})
        .unwrap()
    else {
        panic!()
    };
    let Block(reader) = qa
        .bind(oa, &ipc)
        .unwrap()
        .wait(&[change(port, ADD)], &mut out, None, 10, &mut |_| {})
        .unwrap()
    else {
        panic!()
    };
    send(&mut ipc, b, dst, reply);
    assert_eq!(qb.next_deadline(59), Some(60));
    let mut wb = qb.bind(ob, &ipc).unwrap();
    wb.refresh(59, &mut |w| wakes.push(w));
    assert!(wakes.is_empty());
    assert_eq!(
        wb.resume(timer, &mut out, 59, &mut |_| {}),
        Ok(Block(timer))
    );
    wb.refresh(60, &mut |w| wakes.push(w));
    assert_eq!(wakes, [Wake::Wait(timer)]);
    assert_eq!(wb.resume(timer, &mut out, 60, &mut |_| {}), Ok(Done(0)));
    wakes.clear();
    let mut wa = qa.bind(oa, &ipc).unwrap();
    for now in [61, 62] {
        wa.refresh(now, &mut |w| wakes.push(w));
    }
    assert_eq!(wakes, [Wake::Wait(reader)]);
    assert_eq!(wa.resume(reader, &mut out, 62, &mut |_| {}), Ok(Done(1)));
    assert_eq!(
        (out[0].ident, out[0].udata, out[0].data),
        (port as u64, 42, 1)
    );
    assert_eq!(
        wa.wait(&[], &mut out, Some(0), 63, &mut |_| {}),
        Ok(Done(0))
    );
    let mut need = 0;
    assert_eq!(
        ipc.receive_audited_large(a, port, 24, &mut need, &mut |_| panic!()),
        Err(MsgErr::Ret(m::RCV_TOO_LARGE))
    );
    assert_eq!(need, 28);
    let names = ipc.live_names(a);
    assert_eq!(
        ipc.receive_audited(a, port, 128, &mut |_| false),
        Err(MsgErr::Ret(m::RCV_INVALID_DATA))
    );
    assert_eq!(ipc.live_names(a), names);
    assert_eq!(ipc.queued(a, port), Some(1));
    assert_eq!(
        qa.bind(oa, &ipc).unwrap().wait(
            &[change(port, EV_ENABLE)],
            &mut out,
            Some(0),
            64,
            &mut |_| {}
        ),
        Ok(Done(1))
    );
    ipc.receive_audited(a, port, 128, &mut |bytes| {
        assert_eq!(&bytes[24..28], b"ping");
        assert_eq!(&bytes[36..40], &0u32.to_le_bytes());
        assert_eq!(&bytes[48..], TOKEN.map(u32::to_le_bytes).as_flattened());
        true
    })
    .unwrap();
    assert_eq!(ipc.live_names(a), names + 1);
    assert_eq!(ipc.queued(a, port), Some(0));
    qa.check().unwrap();
    qb.check().unwrap();
    ipc.audit().unwrap();
}

#[test]
fn queued_before_registration_survives_sender_exit_but_not_receiver_death() {
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(a).unwrap();
    let reply = ipc.alloc_receive(b).unwrap();
    let dst = ipc.insert_send(a, port, b).unwrap();
    send(&mut ipc, b, dst, reply);
    ipc.destroy_task(b);
    let owner = Owner::new(a, TOKEN);
    let mut q = Q::new(owner, 3).unwrap();
    let mut out = [Kev::default()];
    assert_eq!(
        q.bind(owner, &ipc)
            .unwrap()
            .wait(&[change(port, ADD)], &mut out, Some(0), 0, &mut |_| {}),
        Ok(Done(1))
    );
    ipc.receive_audited(a, port, 128, &mut |bytes| {
        assert_eq!(&bytes[48..], TOKEN.map(u32::to_le_bytes).as_flattened());
        true
    })
    .unwrap();
    let Block(id) = q
        .bind(owner, &ipc)
        .unwrap()
        .wait(&[change(port, EV_ENABLE)], &mut out, None, 1, &mut |_| {})
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(ipc.destroy_name(a, port), 0);
    let next = ipc.alloc_receive(a).unwrap();
    assert_ne!(next, port);
    let mut wakes = Vec::new();
    let mut bound = q.bind(owner, &ipc).unwrap();
    bound.refresh(2, &mut |w| wakes.push(w));
    assert_eq!(wakes, [Wake::Wait(id)]);
    assert_eq!(bound.resume(id, &mut out, 2, &mut |_| {}), Ok(Done(1)));
    assert_eq!(out[0].ident, port as u64);
    assert_eq!(out[0].flags & (EV_EOF | EV_VANISHED), EV_EOF | EV_VANISHED);
    assert_eq!(
        bound.wait(&[], &mut out, Some(0), 3, &mut |_| {}),
        Ok(Done(0))
    );
    assert_eq!(
        bound.wait(
            &[change(next, ADD | EV_DISABLE)],
            &mut [],
            None,
            4,
            &mut |_| {}
        ),
        Ok(Done(0))
    );
    assert_eq!(ipc.destroy_name(a, next), 0);
    let mut bound = q.bind(owner, &ipc).unwrap();
    assert_eq!(
        bound.wait(
            &[change(next, EV_ENABLE)],
            &mut [],
            None,
            5,
            &mut |_| panic!()
        ),
        Err(errno::EINVAL)
    );
    assert_eq!(
        bound.wait(
            &[change(next, EV_DELETE)],
            &mut [],
            None,
            6,
            &mut |_| panic!()
        ),
        Ok(Done(0))
    );
    ipc.destroy_task(a);
    let reused = ipc.create_task().unwrap();
    assert_eq!(reused, a);
    let mut new_token = TOKEN;
    new_token[7] += 1;
    assert!(q.bind(Owner::new(reused, new_token), &ipc).is_err());
    q.check().unwrap();
    ipc.audit().unwrap();
}

#[test]
fn receiver_dies_between_wake_and_resume() {
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(a).unwrap();
    let reply = ipc.alloc_receive(b).unwrap();
    let dst = ipc.insert_send(a, port, b).unwrap();
    let owner = Owner::new(a, [1; 8]);
    let mut q = Q::new(owner, 3).unwrap();
    let mut out = [Kev::default()];
    let Block(id) = q
        .bind(owner, &ipc)
        .unwrap()
        .wait(&[change(port, ADD)], &mut out, None, 0, &mut |_| {})
        .unwrap()
    else {
        panic!()
    };
    send(&mut ipc, b, dst, reply);
    let mut wakes = Vec::new();
    q.bind(owner, &ipc)
        .unwrap()
        .refresh(1, &mut |w| wakes.push(w));
    assert_eq!(wakes, [Wake::Wait(id)]);
    assert_eq!(ipc.destroy_name(a, port), 0);
    assert_eq!(
        q.bind(owner, &ipc)
            .unwrap()
            .resume(id, &mut out, 2, &mut |_| {}),
        Ok(Done(1))
    );
    assert_eq!(out[0].flags & (EV_EOF | EV_VANISHED), EV_EOF | EV_VANISHED);
    assert_eq!(ipc.live_kmsgs(), 0);
    q.check().unwrap();
    ipc.audit().unwrap();
}
