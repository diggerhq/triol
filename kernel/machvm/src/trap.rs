//! The `_kernelrpc_mach_vm_*_trap` fast paths (x16 = -index). libsystem_kernel calls these
//! instead of MIG messages for allocate, deallocate, protect, map and purgable_control.
//!
//! As in the reference, the target must be a send right to the caller's own task port,
//! else MACH_SEND_INVALID_DEST; pointer arguments are copied in and out through the
//! caller's map.

use crate::abi::*;
use crate::vm::{Env, Fail, MapId, Ret, Vm};
use tirol_mach::ipc::{Ipc, TaskId};
use tirol_memory::FrameSource;
use tirol_mmu::{Arch, Memory};

/// Rebuild an `Env` from a borrowed one (calls below consume theirs).
macro_rules! re {
    ($e:expr) => {
        Env {
            mmu: $e.mmu,
            frames: &mut *$e.frames,
            tables: &mut *$e.tables,
        }
    };
}

/// A pointer argument the caller's map cannot read or write. The reference returns
/// `copyin`'s error here; that value is not pinned yet, so it is reported, not faked.
fn user_ptr(f: Fail) -> Fail {
    match f {
        Fail::Kern(_) => Fail::Unsupported("kernelrpc_bad_user_pointer"),
        other => other,
    }
}

/// Handle a kernelrpc VM trap for `task`, whose map is `map`. `None` if `x16` is not one
/// of them (hand it to F04's `Ipc::trap`). `Ok(kr)` goes to x0; on `Err(f)` x0 gets
/// `f.kr()` and an unsupported tag is reported.
#[allow(clippy::too_many_arguments)]
pub fn kernelrpc<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
    vm: &mut Vm,
    env: Env<'_, M, A, F, T>,
    ipc: &Ipc,
    task: TaskId,
    map: MapId,
    x16: u64,
    a: &[u64; 8],
) -> Option<Ret<u32>> {
    let n = x16 as i64;
    if !(-15..=-10).contains(&n) {
        return None;
    }
    let num = (-n) as u32;
    if !matches!(
        num,
        TRAP_VM_ALLOCATE
            | TRAP_VM_PURGABLE_CONTROL
            | TRAP_VM_DEALLOCATE
            | TRAP_VM_PROTECT
            | TRAP_VM_MAP
    ) {
        return None;
    }
    if ipc.task_of_name(task, a[0] as u32) != Some(task) {
        return Some(Ok(MACH_SEND_INVALID_DEST));
    }
    let mut env = env;
    let r = match num {
        TRAP_VM_ALLOCATE => in_out(vm, &mut env, map, a[1], |vm, env, addr| {
            let lifetime = ipc
                .task_lifetime(task)
                .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))?;
            vm.allocate_for_task(re!(env), map, addr, a[2], a[3] as u32, lifetime)
        }),
        TRAP_VM_MAP => in_out(vm, &mut env, map, a[1], |vm, env, addr| {
            let cur = a[5] as u32;
            vm.map_entry(
                re!(env),
                map,
                addr,
                a[2],
                a[3],
                a[4] as u32,
                None,
                0,
                false,
                cur,
                VM_PROT_ALL,
                VM_INHERIT_DEFAULT,
            )
        }),
        TRAP_VM_DEALLOCATE => vm.deallocate(re!(env), map, a[1], a[2]),
        TRAP_VM_PROTECT => vm.protect(re!(env), map, a[1], a[2], a[3] as u32 != 0, a[4] as u32),
        _ => purgable(vm, &mut env, map, a),
    };
    Some(match r {
        Ok(()) => Ok(KERN_SUCCESS),
        Err(Fail::Kern(k)) => Ok(k),
        Err(f) => Err(f),
    })
}

/// Copy a `mach_vm_address_t` in, run `f`, copy the result out on success.
fn in_out<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
    vm: &mut Vm,
    env: &mut Env<'_, M, A, F, T>,
    map: MapId,
    ptr: u64,
    f: impl FnOnce(&mut Vm, &mut Env<'_, M, A, F, T>, u64) -> Ret<u64>,
) -> Ret<()> {
    let mut b = [0u8; 8];
    vm.copy_in(re!(env), map, ptr, &mut b).map_err(user_ptr)?;
    let addr = f(vm, env, u64::from_le_bytes(b))?;
    vm.copy_out(re!(env), map, ptr, &addr.to_le_bytes())
        .map_err(user_ptr)
}

fn purgable<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
    vm: &mut Vm,
    env: &mut Env<'_, M, A, F, T>,
    map: MapId,
    a: &[u64; 8],
) -> Ret<()> {
    let (addr, control, ptr) = (a[1], a[2] as u32, a[3]);
    let mut b = [0u8; 4];
    vm.copy_in(re!(env), map, ptr, &mut b).map_err(user_ptr)?;
    let state = vm.purgable_control(re!(env), map, addr, control, u32::from_le_bytes(b))?;
    vm.copy_out(re!(env), map, ptr, &state.to_le_bytes())
        .map_err(user_ptr)
}
