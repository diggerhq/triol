mod common;
use common::*;
use tirol_mach::Ipc;
use tirol_machvm::abi::*;
use tirol_machvm::trap::kernelrpc;
use tirol_machvm::{Env, Fail, MapId};

fn rpc(
    w: &mut World,
    ipc: &Ipc,
    t: tirol_mach::TaskId,
    map: MapId,
    n: u32,
    a: [u64; 8],
) -> Option<Result<u32, Fail>> {
    let env = Env {
        mmu: &w.m,
        frames: &mut w.fr,
        tables: &mut w.tb,
    };
    kernelrpc(&mut w.vm, env, ipc, t, map, -(i64::from(n)) as u64, &a)
}

#[test]
fn kernelrpc_traps_act_on_the_callers_own_map() {
    let mut w = world();
    let mut ipc = Ipc::new();
    let ta = ipc.create_task().unwrap();
    let tb = ipc.create_task().unwrap();
    let me = ipc.task_self(ta).unwrap();
    let a = w.map(1);
    // A scratch page for pointer arguments.
    let scratch = call!(w, allocate, a, 0, PAGE, VM_FLAGS_ANYWHERE).unwrap();
    let tag = u64::from(vm_make_tag(VM_MEMORY_MALLOC_SMALL));
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_ALLOCATE,
        [me as u64, scratch, 3 * PAGE, 1 | tag, 0, 0, 0, 0],
    );
    assert_eq!(r, Some(Ok(KERN_SUCCESS)));
    let addr = u64::from_le_bytes(w.user_read(a, scratch, 8).unwrap().try_into().unwrap());
    assert_eq!(addr, scratch + PAGE);
    assert_eq!(
        w.vm.region(a, addr).unwrap().user_tag,
        VM_MEMORY_MALLOC_SMALL
    );
    // protect(set_max = 0, READ), then a store faults with the protection code.
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_PROTECT,
        [me as u64, addr, PAGE, 0, 1, 0, 0, 0],
    );
    assert_eq!(r, Some(Ok(KERN_SUCCESS)));
    assert!(w.user_write(a, addr, b"x").is_err());
    // map_trap: anonymous, copied-out address.
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_MAP,
        [me as u64, scratch, PAGE, 0, 1, 3, 0, 0],
    );
    assert_eq!(r, Some(Ok(KERN_SUCCESS)));
    let m = u64::from_le_bytes(w.user_read(a, scratch, 8).unwrap().try_into().unwrap());
    assert_eq!(m, addr + 3 * PAGE);
    // purgable_control on non-purgeable memory.
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_PURGABLE_CONTROL,
        [me as u64, m, 1, scratch, 0, 0, 0, 0],
    );
    assert_eq!(r, Some(Ok(KERN_INVALID_ARGUMENT)));
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_DEALLOCATE,
        [me as u64, addr, 3 * PAGE, 0, 0, 0, 0, 0],
    );
    assert_eq!(r, Some(Ok(KERN_SUCCESS)));
    assert_eq!(kr_region(&w, a, addr), m);
    // Negative: another task's port name, a bogus name, and not-ours trap numbers.
    let b_self = ipc.task_self(tb).unwrap();
    let other = ipc.insert_send(tb, b_self, ta).unwrap();
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_DEALLOCATE,
        [other as u64, m, PAGE, 0, 0, 0, 0, 0],
    );
    assert_eq!(
        r,
        Some(Ok(MACH_SEND_INVALID_DEST)),
        "a send right to B's task port is not A's own"
    );
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_ALLOCATE,
        [0x1234, scratch, PAGE, 1, 0, 0, 0, 0],
    );
    assert_eq!(r, Some(Ok(MACH_SEND_INVALID_DEST)));
    assert_eq!(rpc(&mut w, &ipc, ta, a, 13, [0; 8]), None);
    assert_eq!(rpc(&mut w, &ipc, ta, a, 31, [0; 8]), None);
    // A bad user pointer is reported, not answered with a guessed code.
    let r = rpc(
        &mut w,
        &ipc,
        ta,
        a,
        TRAP_VM_ALLOCATE,
        [me as u64, 0x10, PAGE, 1, 0, 0, 0, 0],
    );
    assert_eq!(
        r,
        Some(Err(Fail::Unsupported("kernelrpc_bad_user_pointer")))
    );
}

fn kr_region(w: &World, a: MapId, addr: u64) -> u64 {
    w.vm.region(a, addr).unwrap().start
}
