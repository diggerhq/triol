//! Kernel queue invariants independent of the C05 guest transport.
use tirol_mach::{abi::*, msg::parse_send, Ipc, MsgErr};

#[test]
fn queued_identity_survives_exit_reuse_and_failed_copyout() {
    let mut ipc = Ipc::new();
    let server = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(server).unwrap();
    let mut tokens = Vec::new();
    for version in 1..=2 {
        let sender = ipc.create_task().unwrap();
        let send = ipc.insert_send(server, port, sender).unwrap();
        let bytes: Vec<_> = [COPY_SEND as u32, 24, send, 0, 0, 101]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let msg = parse_send(&bytes).unwrap();
        let token = [u32::MAX, 501, 20, 502, 21, 99, 0, version];
        tokens.push(token);
        ipc.send_audited(sender, &msg, token).unwrap();
        ipc.destroy_task(sender);
        ipc.audit().unwrap();
    }
    for (seq, token) in tokens.into_iter().enumerate() {
        let before = ipc.live_kmsgs();
        assert_eq!(
            ipc.receive_audited(server, port, 76, &mut |_| false),
            Err(MsgErr::Ret(RCV_INVALID_DATA))
        );
        assert_eq!(ipc.live_kmsgs(), before);
        ipc.receive_audited(server, port, 76, &mut |buf| {
            assert_eq!(buf.len(), 76);
            assert_eq!(&buf[4..8], &24u32.to_le_bytes());
            let expected: Vec<_> = [0, 52, seq as u32, 501, 20]
                .into_iter()
                .chain(token)
                .flat_map(u32::to_le_bytes)
                .collect();
            assert_eq!(&buf[24..], expected);
            true
        })
        .unwrap();
        ipc.audit().unwrap();
    }
    ipc.destroy_task(server);
    assert_eq!((ipc.live_ports(), ipc.live_kmsgs()), (0, 0));
}

#[test]
fn missing_identity_and_short_receive_have_distinct_outcomes() {
    let mut ipc = Ipc::new();
    let t = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(t).unwrap();
    let bytes: Vec<_> = [MAKE_SEND as u32, 24, port, 0, 0, 102]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let msg = parse_send(&bytes).unwrap();
    ipc.send(t, &msg).unwrap();
    assert_eq!(
        ipc.receive_audited(t, port, 76, &mut |_| panic!()),
        Err(MsgErr::Ret(RCV_INVALID_DATA))
    );
    ipc.receive(t, port, 32, &mut |b| b.len() == 32).unwrap();
    ipc.send_audited(t, &msg, [1; 8]).unwrap();
    assert_eq!(
        ipc.receive_audited(t, port, 75, &mut |_| panic!()),
        Err(MsgErr::Ret(RCV_TOO_LARGE))
    );
    assert_eq!(ipc.live_kmsgs(), 0);
    ipc.audit().unwrap();
}
