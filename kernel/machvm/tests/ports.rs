mod common;
use common::*;
use tirol_mach::abi::{COPY_SEND, MOVE_SEND, RCV_INVALID_DATA, RCV_TOO_LARGE};
use tirol_mach::msg::{encode_send, parse_send, Desc, SendMsg, MAX_SEND};
use tirol_mach::{Ipc, MsgErr, Unsup, MAX_NAMES, MAX_PORTS};
use tirol_machvm::abi::*;
use tirol_machvm::{EntryId, Fail, MapId};

fn detached(mut w: &mut World, map: MapId) -> EntryId {
    let va = call!(
        w,
        allocate,
        map,
        0,
        PAGE,
        VM_FLAGS_ANYWHERE | VM_FLAGS_PURGABLE
    )
    .unwrap();
    w.user_write(map, va, b"data").unwrap();
    let (h, _) = call!(
        w,
        make_memory_entry,
        map,
        PAGE,
        va,
        MAP_MEM_VM_SHARE | VM_PROT_READ
    )
    .unwrap();
    call!(w, deallocate, map, va, PAGE).unwrap();
    h
}

fn message(remote: u32, desc: &[Desc]) -> SendMsg {
    let mut bytes = [0; MAX_SEND];
    let len = encode_send(&mut bytes, (remote, COPY_SEND), (0, 0), 1, Some(desc), &[]);
    parse_send(&bytes[..len]).unwrap()
}

#[test]
fn typed_names_merged_refs_and_slot_reuse() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let entry = detached(&mut w, map);
    let name = w.vm.publish_entry(&mut ipc, a, entry).unwrap();
    let task = ipc.task_self(b).unwrap();
    assert_eq!(name, task); // Same number in different spaces.
    assert_eq!(ipc.task_of_name(a, name), None);
    assert_eq!(ipc.task_of_name(b, task), Some(b));
    let ordinary = ipc.alloc_receive(a).unwrap();
    assert_eq!(ipc.make_send_local(a, ordinary), KERN_SUCCESS);
    for (who, wrong) in [(b, task), (a, ordinary), (a, 0), (a, u32::MAX)] {
        assert_eq!(
            w.vm.entry_for_port(&ipc, who, wrong),
            Err(Fail::Kern(KERN_INVALID_RIGHT))
        );
    }
    assert_eq!(
        ipc.send(a, &message(name, &[])),
        Err(MsgErr::Unsupported(Unsup::KobjectMsg))
    );
    assert_eq!(
        w.vm.publish_entry(&mut ipc, b, entry),
        Err(Fail::Kern(KERN_INVALID_RIGHT))
    );
    assert_eq!(
        call!(w, entry_release, entry),
        Err(Fail::Kern(KERN_INVALID_RIGHT))
    );
    let other = ipc.insert_send(a, name, b).unwrap();
    assert_eq!(ipc.insert_send(a, name, b), Some(other));
    ipc.destroy_task(a);
    assert_eq!(ipc.deallocate(b, other), KERN_SUCCESS);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(0));
    assert_eq!(w.vm.entry_for_port(&ipc, b, other), Ok(entry));
    assert_eq!(w.vm.resident_frames(), 1);
    assert_eq!(ipc.deallocate(b, other), KERN_SUCCESS);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(0));
    assert_eq!(
        (
            w.vm.resident_frames(),
            w.vm.live_objects(),
            ipc.live_ports()
        ),
        (0, 0, 1)
    );
    let reused = detached(&mut w, map);
    assert_eq!(reused, entry);
    let new_name = w.vm.publish_entry(&mut ipc, b, reused).unwrap();
    assert_ne!(other, new_name);
    assert_eq!(
        w.vm.entry_for_port(&ipc, b, other),
        Err(Fail::Kern(KERN_INVALID_RIGHT))
    );
    ipc.destroy_task(b);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
    assert_eq!(ipc.live_ports(), 0);
    ipc.audit().unwrap();
}

#[test]
fn message_alone_holds_entry_through_rollback_delivery_and_discard() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let rx = ipc.alloc_receive(b).unwrap();
    let tx = ipc.insert_send(b, rx, a).unwrap();
    for case in 0..3 {
        let entry = detached(&mut w, map);
        let name = w.vm.publish_entry(&mut ipc, a, entry).unwrap();
        let right = Desc {
            name,
            disp: MOVE_SEND,
        };
        // A failed second move must roll the first one back.
        assert!(ipc.send(a, &message(tx, &[right, right])).is_err());
        assert_eq!(w.vm.entry_for_port(&ipc, a, name), Ok(entry));
        ipc.send(a, &message(tx, &[right])).unwrap();
        assert_eq!(
            w.vm.entry_for_port(&ipc, a, name),
            Err(Fail::Kern(KERN_INVALID_RIGHT))
        );
        assert_eq!(
            ipc.receive(b, rx, 128, &mut |_| false),
            Err(MsgErr::Ret(RCV_INVALID_DATA))
        );
        ipc.audit().unwrap();
        assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(0));
        assert_eq!(w.vm.resident_frames(), 1);
        match case {
            0 => {
                let mut received = 0;
                ipc.receive(b, rx, 128, &mut |msg| {
                    received = u32::from_le_bytes(msg[28..32].try_into().unwrap());
                    true
                })
                .unwrap();
                assert_eq!(w.vm.entry_for_port(&ipc, b, received), Ok(entry));
                assert_eq!(ipc.destroy_name(b, received), KERN_SUCCESS);
            }
            1 => assert_eq!(
                ipc.receive(b, rx, 0, &mut |_| unreachable!()),
                Err(MsgErr::Ret(RCV_TOO_LARGE))
            ),
            _ => ipc.destroy_task(b),
        }
        assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
        assert_eq!((w.vm.resident_frames(), w.vm.live_objects()), (0, 0));
        ipc.audit().unwrap();
    }
    ipc.destroy_task(a);
    assert_eq!(ipc.live_ports(), 0);
}

#[test]
fn full_tables_leave_unpublished_entry_owned_by_caller() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let entry = detached(&mut w, map);
    let names: Vec<_> = (0..MAX_NAMES)
        .map(|_| ipc.alloc_receive(a).unwrap())
        .collect();
    assert_eq!(
        w.vm.publish_entry(&mut ipc, a, entry),
        Err(Fail::Kern(KERN_RESOURCE_SHORTAGE))
    );
    assert_eq!(ipc.live_ports(), 2 + MAX_NAMES);
    while ipc.live_ports() < MAX_PORTS {
        ipc.alloc_receive(b).unwrap();
    }
    assert_eq!(
        w.vm.publish_entry(&mut ipc, b, entry),
        Err(Fail::Kern(KERN_RESOURCE_SHORTAGE))
    );
    assert_eq!(ipc.destroy_name(a, names[0]), KERN_SUCCESS);
    let name = w.vm.publish_entry(&mut ipc, b, entry).unwrap();
    assert_eq!(w.vm.entry_for_port(&ipc, b, name), Ok(entry));
    ipc.destroy_task(a);
    ipc.destroy_task(b);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
    assert_eq!((w.vm.resident_frames(), ipc.live_ports()), (0, 0));
    ipc.audit().unwrap();
}

#[test]
fn independent_ports_keep_distinct_entries_and_mapping_permissions() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let first = detached(&mut w, map);
    let second = detached(&mut w, map);
    let name2 = w.vm.publish_entry(&mut ipc, a, second).unwrap();
    let name1 = w.vm.publish_entry(&mut ipc, a, first).unwrap();
    assert_eq!(w.vm.entry_for_port(&ipc, a, name2), Ok(second));
    assert_eq!(ipc.destroy_name(a, name2), KERN_SUCCESS);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
    assert_eq!(w.vm.resident_frames(), 1);
    let resolved = w.vm.entry_for_port(&ipc, a, name1).unwrap();
    assert_eq!(resolved, first);
    let mut map_with = |prot| {
        call!(
            w,
            map_entry,
            map,
            0,
            PAGE,
            0,
            VM_FLAGS_ANYWHERE,
            Some(resolved),
            0,
            false,
            prot,
            prot,
            VM_INHERIT_SHARE
        )
    };
    assert_eq!(
        map_with(VM_PROT_DEFAULT),
        Err(Fail::Kern(KERN_INVALID_RIGHT))
    );
    let va = map_with(VM_PROT_READ).unwrap();
    ipc.destroy_task(a);
    assert_eq!(call!(w, reap_entry_ports, &mut ipc), Ok(1));
    assert_eq!(w.user_read(map, va, 4).unwrap(), b"data");
    call!(w, deallocate, map, va, PAGE).unwrap();
    assert_eq!(
        (
            w.vm.resident_frames(),
            w.vm.live_objects(),
            ipc.live_ports()
        ),
        (0, 0, 0)
    );
    ipc.audit().unwrap();
}
