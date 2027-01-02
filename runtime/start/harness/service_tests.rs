//! Host tests of the single-child EL1 registry and Mach send path.
use super::{c05_thread_init, delivery, registry, Ports, EMPTY_PORTS};
use tirol_mach::abi::*;
use tirol_mig::{
    bootstrap,
    codec::{parse_reply, Reply},
    wire,
};

const MACH: &str = "com.apple.coreservices.launchservicesd.mach";
const XPC: &str = "com.apple.coreservices.launchservicesd";

// Only the C trap glue is replaced. The caller supplies a valid stack buffer
// for this synchronous copy, and delivery provides a disjoint destination.
#[no_mangle]
unsafe extern "C" fn c05_copyin(src: u64, dst: *mut u8, len: usize) -> u32 {
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, dst, len) };
    0
}

#[no_mangle]
extern "C" fn c05_copyout(_: u64, _: *const u8, _: usize) -> u32 {
    1
}

#[no_mangle]
extern "C" fn c05_task_audit(_: *mut u32) {
    // current_audit initializes all eight words to zero.
}

#[test]
fn only_listener_endpoints_can_be_published() {
    let mut p = EMPTY_PORTS;
    assert_ne!(c05_thread_init(&mut p), 0);
    let owner = p.thread.unwrap().0;
    let before = p.ipc.live_names(owner);
    for other in [
        "",
        "com.apple.tccd",
        "com.apple.coreservices.launchservicesd.mach.extra",
        "com.apple.coreservices.launchservicesd\0",
        "test.new-service",
    ] {
        assert_ne!(registry::declare(&mut p, other, None), 0);
        assert_ne!(registry::declare(&mut p, MACH, Some(other)), 0);
    }
    assert_ne!(registry::declare(&mut p, MACH, Some(MACH)), 0);
    assert_eq!(p.ipc.live_names(owner), before);
    assert!(p.registry.is_none());
    assert_eq!(registry::declare(&mut p, MACH, None), 0);
}

fn call(p: &mut Ports, reply: u32, name: &str, lookup: bool) -> Reply {
    let mut buf = [0; wire::LOOK_UP2_REQ];
    let boot = p.get_bootstrap().unwrap();
    let (id, options, len, ty, tail) = if lookup {
        (
            wire::LOOK_UP2,
            0x0300_0003,
            bootstrap::encode_look_up(&mut buf, boot, reply, name.as_bytes(), 0, [0; 16], 0x88),
            PORT_SEND,
            0,
        )
    } else {
        (
            wire::CHECK_IN2,
            3,
            bootstrap::encode_check_in(&mut buf, boot, reply, name.as_bytes()),
            PORT_RECEIVE,
            24,
        )
    };
    let args = [
        0,
        options,
        len.unwrap() as u64,
        buf.len() as u64,
        reply as u64,
        0,
        0,
    ];
    let mut used = 0;
    assert_eq!(
        registry::c05_registry_call(p, &args, &mut buf, &mut used),
        0
    );
    p.ipc.deallocate(p.thread.unwrap().2, boot);
    parse_reply(&buf[..used as usize], id, ty, tail).0.unwrap()
}

#[test]
fn registry_returns_no_rights_for_unknown_services() {
    let mut p = EMPTY_PORTS;
    assert_ne!(c05_thread_init(&mut p), 0);
    assert_eq!(registry::declare(&mut p, MACH, Some(XPC)), 0);
    let (owner, _, task) = p.thread.unwrap();
    let reply = p.ipc.alloc_receive(task).unwrap();
    let counts = |p: &Ports| (p.ipc.live_names(owner), p.ipc.live_names(task));
    // A task-local special port does not confer root registry identity.
    p.ipc.make_send_local(task, reply);
    let root = p.get_bootstrap().unwrap();
    p.set_bootstrap(reply).unwrap();
    assert!(!p.registry.as_ref().unwrap().owns(&p.ipc, task, reply));
    p.set_bootstrap(root).unwrap();
    let before = counts(&p);
    assert_eq!(
        call(&mut p, reply, MACH, false),
        Reply::Error(wire::BOOTSTRAP_NOT_PRIVILEGED)
    );
    p.service_job = true;
    for name in [
        "com.apple.tccd",
        "test.capture",
        "test.private-data",
        "com.apple.coreservices.launchservicesd.extra",
    ] {
        for lookup in [true, false] {
            assert_eq!(
                call(&mut p, reply, name, lookup),
                Reply::Error(wire::BOOTSTRAP_UNKNOWN_SERVICE)
            );
            assert_eq!(counts(&p), before);
            assert_eq!(p.ipc.queued(task, reply), Some(0));
        }
    }
    let endpoints = [MACH, XPC].map(|name| {
        let Reply::Port(send) = call(&mut p, reply, name, true) else {
            panic!()
        };
        let Reply::Port(receive) = call(&mut p, reply, name, false) else {
            panic!()
        };
        assert!(p.ipc.sends_to(task, send.name, task, receive.name));
        receive.name
    });
    assert_ne!(endpoints[0], endpoints[1]);
}

fn deliver(p: &mut Ports, words: &[u32]) -> u32 {
    let args = [
        words.as_ptr() as u64,
        (SEND_MSG | SEND_TIMEOUT) as u64,
        core::mem::size_of_val(words) as u64,
        0,
        0,
        1000,
        0,
    ];
    delivery::c05_delivery(p, &args, &mut 0)
}

#[test]
fn xpc_handshake_cannot_transfer_receive_right() {
    let mut p = EMPTY_PORTS;
    assert_ne!(c05_thread_init(&mut p), 0);
    let task = p.thread.unwrap().2;
    let peer = p.ipc.create_task().unwrap();
    let target = p.ipc.alloc_receive(peer).unwrap();
    let dest = p.ipc.insert_send(peer, target, task).unwrap();
    let tx = p.ipc.alloc_receive(task).unwrap();
    assert_eq!(p.ipc.make_send_local(task, tx), KERN_SUCCESS);
    let rx = p.ipc.alloc_receive(task).unwrap();
    // libxpc 12de628 connection.m check-in descriptor pair.
    let mut words = [
        BITS_COMPLEX | u32::from(COPY_SEND),
        52,
        dest,
        0,
        0,
        0x7730_3074,
        2,
        tx,
        0,
        u32::from(MOVE_RECEIVE) << 16,
        rx,
        0,
        u32::from(MAKE_SEND) << 16,
    ];
    assert_eq!(deliver(&mut p, &words), SEND_INVALID_HEADER);
    assert_eq!(p.ipc.queued(peer, target), Some(0));
    assert_eq!(p.ipc.queued(task, tx), Some(0));
    words[9] = u32::from(COPY_SEND) << 16;
    assert_eq!(deliver(&mut p, &words), MSG_SUCCESS);
}

#[test]
fn apple_event_to_existing_right_is_not_queued() {
    let mut p = EMPTY_PORTS;
    assert_ne!(c05_thread_init(&mut p), 0);
    let task = p.thread.unwrap().2;
    let peer = p.ipc.create_task().unwrap();
    let target = p.ipc.alloc_receive(peer).unwrap();
    let dest = p.ipc.insert_send(peer, target, task).unwrap();
    let reply = p.ipc.alloc_receive(task).unwrap();
    let extra = p.ipc.alloc_receive(task).unwrap();
    let send = |p: &mut Ports, id: u32, complex: bool| {
        let size = if complex { 40 } else { 24 };
        let bits = u32::from(COPY_SEND)
            | (u32::from(MAKE_SEND_ONCE) << 8)
            | if complex { BITS_COMPLEX } else { 0 };
        let words = [
            bits,
            size,
            dest,
            reply,
            0,
            id,
            1,
            extra,
            0,
            u32::from(MAKE_SEND) << 16,
        ];
        deliver(p, &words[..size as usize / 4])
    };
    for complex in [false, true] {
        assert_eq!(send(&mut p, 0x4c53_4401, complex), SEND_INVALID_DEST);
        assert_eq!(p.ipc.queued(peer, target), Some(0));
    }
    assert_eq!(send(&mut p, 0x4c53_4400, true), MSG_SUCCESS);
    assert_eq!(p.ipc.queued(peer, target), Some(1));
}
