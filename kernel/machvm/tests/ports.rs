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

// Use the actual allocation trap so the kernel records the verified allocator.
// The scratch page is unrelated to the charged object.
fn allocation(w: &mut World, ipc: &Ipc, task: tirol_mach::TaskId, control: u32, map: MapId) -> u64 {
    let scratch = call!(*w, allocate, map, 0, PAGE, VM_FLAGS_ANYWHERE).unwrap();
    let args = [
        control.into(),
        scratch,
        2 * PAGE,
        (VM_FLAGS_ANYWHERE | VM_FLAGS_PURGABLE).into(),
        0,
        0,
        0,
        0,
    ];
    assert_eq!(
        tirol_machvm::trap::kernelrpc(&mut w.vm, env!(w), ipc, task, map, (-10i64) as u64, &args),
        Some(Ok(KERN_SUCCESS))
    );
    let va = u64::from_le_bytes(w.user_read(map, scratch, 8).unwrap().try_into().unwrap());
    call!(*w, deallocate, map, scratch, PAGE).unwrap();
    va
}

const GRAPHICS: i32 = VM_LEDGER_TAG_GRAPHICS;

#[test]
fn object_balance_follows_faults_retag_purge_and_final_mapping() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let me = ipc.task_self(a).unwrap();
    let va = allocation(&mut w, &ipc, a, me, map);
    let mut names = [0; 2];
    for name in &mut names {
        let (h, _) = call!(
            w,
            make_memory_entry,
            map,
            2 * PAGE,
            va,
            MAP_MEM_VM_SHARE | VM_PROT_DEFAULT
        )
        .unwrap();
        *name = w.vm.publish_entry(&mut ipc, a, h).unwrap();
    }
    w.user_write(map, va, b"x").unwrap();
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), Default::default());
    for name in names {
        w.vm.claim_entry(&ipc, a, name, me, GRAPHICS, 0).unwrap();
        let balance = w.vm.ledger(&ipc, a, GRAPHICS).unwrap();
        assert_eq!((balance.objects, balance.nonvolatile_bytes), (1, PAGE));
    }
    w.user_write(map, va + PAGE, b"y").unwrap();
    assert_eq!(
        w.vm.ledger(&ipc, a, GRAPHICS).unwrap().nonvolatile_bytes,
        2 * PAGE
    );
    w.vm.claim_entry(&ipc, a, names[0], me, VM_LEDGER_TAG_MEDIA, 0)
        .unwrap();
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), Default::default());
    for name in names {
        assert_eq!(
            call!(w, ipc_update, &mut ipc, |i| i.deallocate(a, name)),
            Ok(KERN_SUCCESS)
        );
    }
    let media = VM_LEDGER_TAG_MEDIA;
    assert_eq!(
        w.vm.ledger(&ipc, a, media).unwrap().nonvolatile_bytes,
        2 * PAGE
    );
    call!(
        w,
        purgable_control,
        map,
        va,
        VM_PURGABLE_SET_STATE,
        VM_PURGABLE_VOLATILE
    )
    .unwrap();
    let balance = w.vm.ledger(&ipc, a, media).unwrap();
    assert_eq!(
        (balance.nonvolatile_bytes, balance.volatile_bytes),
        (0, 2 * PAGE)
    );
    call!(w, purgable_control, map, 0, VM_PURGABLE_PURGE_ALL, 0).unwrap();
    let balance = w.vm.ledger(&ipc, a, media).unwrap();
    assert_eq!(
        (
            balance.objects,
            balance.nonvolatile_bytes,
            balance.volatile_bytes
        ),
        (1, 0, 0)
    );
    call!(w, map_destroy, map).unwrap();
    assert_eq!(w.vm.ledger(&ipc, a, media).unwrap(), Default::default());
}

#[test]
fn denied_claims_cannot_move_charges_or_reuse_task_lifetimes() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let me = ipc.task_self(a).unwrap();
    let him = ipc.task_self(b).unwrap();
    let foreign = ipc.insert_send(b, him, a).unwrap();
    let va = allocation(&mut w, &ipc, a, me, map);
    w.user_write(map, va, b"x").unwrap();
    let (h, _) = call!(w, make_memory_entry, map, 2 * PAGE, va, VM_PROT_DEFAULT).unwrap();
    let name = w.vm.publish_entry(&mut ipc, a, h).unwrap();
    let peer = ipc.insert_send(a, name, b).unwrap();
    assert_eq!(
        w.vm.claim_entry(&ipc, b, peer, him, GRAPHICS, 0),
        Err(Fail::Kern(KERN_NO_ACCESS))
    );
    w.vm.claim_entry(&ipc, a, name, me, GRAPHICS, 0).unwrap();
    let before = w.vm.ledger(&ipc, a, GRAPHICS).unwrap();
    for (entry, owner, tag, flags, error) in [
        (me, me, 1, 0, KERN_INVALID_RIGHT),
        (name, name, 1, 0, KERN_INVALID_RIGHT),
        (name, foreign, 1, 0, KERN_NO_ACCESS),
        (name, me, VM_LEDGER_TAG_NETWORK, 0, KERN_NO_ACCESS),
        (name, me, 0, 0, KERN_INVALID_ARGUMENT),
        (name, me, 6, 0, KERN_INVALID_ARGUMENT),
        (name, me, 1, 1, KERN_INVALID_ARGUMENT),
    ] {
        assert_eq!(
            w.vm.claim_entry(&ipc, a, entry, owner, tag, flags),
            Err(Fail::Kern(error))
        );
    }
    for (addr, size, extra) in [
        (va, PAGE, 0),
        (va + PAGE, PAGE, 0),
        (va, 2 * PAGE, MAP_MEM_VM_COPY),
    ] {
        let (part, _) = call!(w, make_memory_entry, map, size, addr, VM_PROT_READ | extra).unwrap();
        let bad = w.vm.publish_entry(&mut ipc, a, part).unwrap();
        assert_eq!(
            w.vm.claim_entry(&ipc, a, bad, me, 1, 0),
            Err(Fail::Kern(KERN_INVALID_ARGUMENT))
        );
    }
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), before);
    call!(w, map_destroy, map).unwrap();
    call!(w, ipc_update, &mut ipc, |i| i.destroy_task(a)).unwrap();
    assert_eq!(w.vm.live_objects(), 1);
    let reused = ipc.create_task().unwrap();
    assert_eq!(a, reused);
    let control = ipc.task_self(reused).unwrap();
    let received = ipc.insert_send(b, peer, reused).unwrap();
    assert_eq!(
        w.vm.ledger(&ipc, reused, GRAPHICS).unwrap(),
        Default::default()
    );
    assert_eq!(
        w.vm.claim_entry(&ipc, reused, received, control, GRAPHICS, 0),
        Err(Fail::Kern(KERN_NO_ACCESS))
    );
    for task in [reused, b] {
        call!(w, ipc_update, &mut ipc, |i| i.destroy_task(task)).unwrap();
    }
    assert_eq!(
        (
            w.vm.resident_frames(),
            w.vm.live_objects(),
            ipc.live_ports()
        ),
        (0, 0, 0)
    );
}

#[test]
fn failed_receive_reaps_only_when_the_message_was_consumed() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let me = ipc.task_self(a).unwrap();
    let b = ipc.create_task().unwrap();
    let rx = ipc.alloc_receive(b).unwrap();
    let tx = ipc.insert_send(b, rx, a).unwrap();
    let va = allocation(&mut w, &ipc, a, me, map);
    w.user_write(map, va, b"x").unwrap();
    let (entry, _) = call!(w, make_memory_entry, map, 2 * PAGE, va, VM_PROT_READ).unwrap();
    let name = w.vm.publish_entry(&mut ipc, a, entry).unwrap();
    call!(w, map_destroy, map).unwrap();
    w.vm.claim_entry(&ipc, a, name, me, GRAPHICS, 0).unwrap();
    ipc.send(
        a,
        &message(
            tx,
            &[Desc {
                name,
                disp: MOVE_SEND,
            }],
        ),
    )
    .unwrap();
    assert_eq!(
        call!(w, ipc_update, &mut ipc, |i| i.receive(
            b,
            rx,
            128,
            &mut |_| false
        )),
        Ok(Err(MsgErr::Ret(RCV_INVALID_DATA)))
    );
    assert_eq!(
        w.vm.ledger(&ipc, a, GRAPHICS).unwrap().nonvolatile_bytes,
        PAGE
    );
    assert_eq!(
        call!(w, ipc_update, &mut ipc, |i| i.receive(
            b,
            rx,
            0,
            &mut |_| unreachable!()
        )),
        Ok(Err(MsgErr::Ret(RCV_TOO_LARGE)))
    );
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), Default::default());
    assert_eq!(w.vm.resident_frames(), 0);
    ipc.audit().unwrap();
}

#[test]
fn token_claim_rejects_foreign_and_recycled_identities() {
    let mut w = world();
    let map = w.map(1);
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let me = ipc.task_self(a).unwrap();
    let local = ipc.create_identity_token(a).unwrap();
    let other = ipc.create_identity_token(b).unwrap();
    let foreign = ipc.insert_send(b, other, a).unwrap();
    assert_eq!(ipc.task_of_name(a, local), None);
    assert_eq!(ipc.identity_target(a, me), None);
    assert_eq!(ipc.identity_target(a, foreign), Some(b));
    let va = allocation(&mut w, &ipc, a, me, map);
    w.user_write(map, va, b"pixel").unwrap();
    let (h, _) = call!(w, make_memory_entry, map, 2 * PAGE, va, VM_PROT_DEFAULT).unwrap();
    let name = w.vm.publish_entry(&mut ipc, a, h).unwrap();
    w.vm.claim_entry(&ipc, a, name, local, GRAPHICS, 0).unwrap();
    let balance = w.vm.ledger(&ipc, a, GRAPHICS).unwrap();
    assert_eq!((balance.objects, balance.nonvolatile_bytes), (1, PAGE));
    assert_eq!(
        w.vm.claim_entry(&ipc, a, name, foreign, VM_LEDGER_TAG_MEDIA, 0),
        Err(Fail::Kern(KERN_NO_ACCESS))
    );
    call!(w, ipc_update, &mut ipc, |i| i.destroy_task(b)).unwrap();
    assert_eq!(ipc.create_task(), Some(b));
    assert_eq!(ipc.identity_target(a, foreign), None);
    assert_eq!(ipc.deallocate(a, local), KERN_SUCCESS);
    for stale in [local, foreign] {
        assert_eq!(
            w.vm.claim_entry(&ipc, a, name, stale, VM_LEDGER_TAG_MEDIA, 0),
            Err(Fail::Kern(KERN_INVALID_RIGHT))
        );
    }
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), balance);
    assert_eq!(
        w.vm.ledger(&ipc, a, VM_LEDGER_TAG_MEDIA).unwrap(),
        Default::default()
    );
    call!(w, map_destroy, map).unwrap();
    call!(w, ipc_update, &mut ipc, |i| i.destroy_name(a, name)).unwrap();
    assert_eq!(w.vm.ledger(&ipc, a, GRAPHICS).unwrap(), Default::default());
    assert_eq!(w.vm.resident_frames(), 0);
    for t in [a, b] {
        call!(w, ipc_update, &mut ipc, |i| i.destroy_task(t)).unwrap();
    }
    assert_eq!(ipc.live_ports(), 0);
    ipc.audit().unwrap();
}

#[test]
fn queued_token_holds_one_right_until_discard() {
    let mut ipc = Ipc::new();
    let a = ipc.create_task().unwrap();
    let b = ipc.create_task().unwrap();
    let rx = ipc.alloc_receive(b).unwrap();
    let tx = ipc.insert_send(b, rx, a).unwrap();
    let base = ipc.live_ports();
    for _ in 0..MAX_PORTS + 1 {
        let name = ipc.create_identity_token(a).unwrap();
        ipc.send(
            a,
            &message(
                tx,
                &[Desc {
                    name,
                    disp: MOVE_SEND,
                }],
            ),
        )
        .unwrap();
        assert_eq!(ipc.identity_target(a, name), None);
        assert_eq!(ipc.live_ports(), base + 1);
        assert_eq!(
            ipc.receive(b, rx, 0, &mut |_| unreachable!()),
            Err(MsgErr::Ret(RCV_TOO_LARGE))
        );
        assert_eq!(ipc.live_ports(), base);
        ipc.audit().unwrap();
    }
    while ipc.alloc_receive(a).is_some() {}
    let full = ipc.live_ports();
    assert_eq!(ipc.create_identity_token(a), None);
    assert_eq!(ipc.live_ports(), full);
    ipc.destroy_task(a);
    ipc.destroy_task(b);
    assert_eq!(ipc.live_ports(), 0);
}
