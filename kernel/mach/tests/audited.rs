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

#[test]
fn live_send_requires_the_exact_receiver_even_after_slot_reuse() {
    let mut ipc = Ipc::new();
    let client = ipc.create_task().unwrap();
    let peer = ipc.create_task().unwrap();
    let other = ipc.create_task().unwrap();
    let receive = ipc.alloc_receive(peer).unwrap();
    let unrelated = ipc.alloc_receive(other).unwrap();
    assert_eq!(receive, unrelated);
    let send = ipc.insert_send(peer, receive, client).unwrap();
    assert!(ipc.sends_to(client, send, peer, receive));
    assert!(!ipc.sends_to(client, send, other, unrelated));
    assert!(!ipc.sends_to(peer, receive, peer, receive));
    ipc.destroy_task(peer);
    let replacement = ipc.create_task().unwrap();
    assert_eq!(replacement, peer);
    let fresh = ipc.alloc_receive(replacement).unwrap();
    assert_eq!(fresh, receive);
    let next = ipc.insert_send(replacement, fresh, client).unwrap();
    assert!(ipc.sends_to(client, next, replacement, fresh));
    assert!(!ipc.sends_to(client, send, replacement, fresh));
    assert_eq!(ipc.deallocate(client, next), KERN_SUCCESS);
    assert!(!ipc.sends_to(client, next, replacement, fresh));
    ipc.audit().unwrap();
}

#[test]
fn kernel_and_root_process_have_distinct_security_tokens() {
    let mut ipc = Ipc::new();
    let t = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(t).unwrap();
    let bytes: Vec<_> = [MAKE_SEND as u32, 24, port, 0, 0, 504]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let msg = parse_send(&bytes).unwrap();
    for (audit, gid) in [([0; 8], 1u32), ([0, 0, 0, 0, 0, 1, 0, 1], 0u32)] {
        ipc.send_audited(t, &msg, audit).unwrap();
        ipc.receive_audited(t, port, 76, &mut |buf| {
            assert_eq!(&buf[36..40], &0u32.to_le_bytes());
            assert_eq!(&buf[40..44], &gid.to_le_bytes());
            true
        })
        .unwrap();
    }
}

#[test]
fn large_reports_body_and_preserves_queued_identity_across_sender_exit() {
    let mut ipc = Ipc::new();
    let receiver = ipc.create_task().unwrap();
    let port = ipc.alloc_receive(receiver).unwrap();
    let sender = ipc.create_task().unwrap();
    let dest = ipc.insert_send(receiver, port, sender).unwrap();
    let bytes: Vec<_> = [COPY_SEND as u32, 24, dest, 0, 0, 101]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let token = [u32::MAX, 501, 20, 501, 20, 87, 0, 7];
    ipc.send_audited(sender, &parse_send(&bytes).unwrap(), token)
        .unwrap();
    ipc.destroy_task(sender);
    let mut required = 0;
    for capacity in [0, 24, 75] {
        assert_eq!(
            ipc.receive_audited_large(receiver, port, capacity, &mut required, &mut |_| panic!()),
            Err(MsgErr::Ret(RCV_TOO_LARGE))
        );
        assert_eq!(required, 24);
        assert_eq!(ipc.queued(receiver, port), Some(1));
        ipc.audit().unwrap();
    }
    ipc.receive_audited_large(receiver, port, 76, &mut required, &mut |buf| {
        assert_eq!(&buf[32..36], &0u32.to_le_bytes());
        assert_eq!(&buf[64..68], &87u32.to_le_bytes());
        assert_eq!(&buf[72..76], &7u32.to_le_bytes());
        true
    })
    .unwrap();
    assert_eq!(ipc.queued(receiver, port), Some(0));
    ipc.audit().unwrap();
}

#[test]
fn short_large_receive_preserves_send_once_and_reports_peer_death() {
    let mut ipc = Ipc::new();
    let server = ipc.create_task().unwrap();
    let client = ipc.create_task().unwrap();
    let rx = ipc.alloc_receive(server).unwrap();
    let dest = ipc.insert_send(server, rx, client).unwrap();
    let reply = ipc.alloc_receive(client).unwrap();
    let bytes: Vec<_> = [0x1513u32, 24, dest, reply, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    ipc.send(client, &parse_send(&bytes).unwrap()).unwrap();
    let mut size = 0;
    assert_eq!(
        ipc.receive_large(server, rx, 31, &mut size, &mut |_| panic!()),
        Err(MsgErr::Ret(RCV_TOO_LARGE))
    );
    assert_eq!(size, 24);
    let mut once = 0;
    ipc.receive_large(server, rx, 32, &mut size, &mut |bytes| {
        once = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        true
    })
    .unwrap();
    assert_eq!(ipc.port_type(server, once), Ok(1 << 18));
    assert_eq!(ipc.mod_refs(client, reply, RIGHT_RECEIVE, -1), 0);
    assert_eq!(ipc.port_type(server, once), Ok(1 << 20));
    assert_eq!(ipc.deallocate(server, once), 0);
    assert_eq!(ipc.port_type(server, once), Err(KERN_INVALID_NAME));
    ipc.audit().unwrap();
}

#[test]
fn notification_once_is_moved_and_survives_failed_copyout() {
    let mut ipc = Ipc::new();
    let client = ipc.create_task().unwrap();
    let kernel = ipc.create_task().unwrap();
    let inbox = ipc.alloc_receive(client).unwrap();
    assert_eq!(ipc.transfer_once(client, inbox, kernel, false), None);
    let held = ipc.transfer_once(client, inbox, kernel, true).unwrap();
    assert_eq!(ipc.port_type(kernel, held), Ok(1 << 18));
    while ipc.alloc_receive(client).is_some() {}
    assert_eq!(ipc.transfer_once(kernel, held, client, false), None);
    assert_eq!(ipc.port_type(kernel, held), Ok(1 << 18));
    let other = ipc.create_task().unwrap();
    let returned = ipc.transfer_once(kernel, held, other, false).unwrap();
    assert_eq!(ipc.port_type(kernel, held), Err(KERN_INVALID_NAME));
    assert_eq!(ipc.port_type(other, returned), Ok(1 << 18));
    ipc.destroy_task(client);
    assert_eq!(ipc.port_type(other, returned), Ok(1 << 20));
    ipc.destroy_task(other);
    ipc.destroy_task(kernel);
    ipc.audit().unwrap();
    assert_eq!(ipc.live_ports(), 0);
}
