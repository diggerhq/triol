//! The user-client entry: Tirol v0 scalar selectors (see `abi::SEL_*`).
//!
//! Until K07 lands, nothing routes an `IOConnectCallScalarMethod` here; the host tests and
//! the QEMU harness call [`call`] directly from a stand-in trap (see README "Stubs").

use crate::abi::*;
use crate::root::{Caller, Fail, Ret, Root, Spec};
use tirol_mach::Ipc;
use tirol_machvm::{Env, Vm};
use tirol_memory::FrameSource;
use tirol_mmu::{Arch, Memory};

fn u32_arg(v: u64) -> Ret<u32> {
    u32::try_from(v).map_err(|_| Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
}

/// Run selector `sel` for `caller`. Scalar outputs go to `out`; unused ones stay 0.
#[allow(clippy::too_many_arguments)]
pub fn call<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
    root: &mut Root,
    vm: &mut Vm,
    env: Env<'_, M, A, F, T>,
    ipc: &mut Ipc,
    caller: Caller,
    sel: u32,
    a: &[u64; 6],
    out: &mut [u64; 4],
) -> Ret<()> {
    *out = [0; 4];
    match sel {
        SEL_CREATE => {
            let spec = Spec {
                width: u32_arg(a[0])?,
                height: u32_arg(a[1])?,
                pixel_format: u32_arg(a[2])?,
                bytes_per_row: a[3],
                flags: u32_arg(a[4])?,
                alloc_size: a[5],
            };
            let (id, addr) = root.create(vm, env, caller, &spec)?;
            let l = root.layout(id).expect("just created");
            *out = [u64::from(id), addr, l.alloc_size, l.planes[0].bpr];
        }
        SEL_RELEASE => root.release(vm, env, caller, u32_arg(a[0])?)?,
        SEL_LOCK => out[0] = u64::from(root.lock(caller, u32_arg(a[0])?, u32_arg(a[1])?)?),
        SEL_UNLOCK => out[0] = u64::from(root.unlock(caller, u32_arg(a[0])?, u32_arg(a[1])?)?),
        SEL_LOOKUP => {
            let id = u32_arg(a[0])?;
            out[0] = root.lookup(vm, env, caller, id)?;
            out[1] = root.layout(id).expect("looked up").alloc_size;
        }
        SEL_CREATE_PORT => out[0] = u64::from(root.create_port(ipc, caller, u32_arg(a[0])?)?),
        SEL_LOOKUP_PORT => {
            let (id, addr) = root.lookup_port(vm, env, ipc, caller, u32_arg(a[0])?)?;
            *out = [
                u64::from(id),
                addr,
                root.layout(id).expect("looked up").alloc_size,
                0,
            ];
        }
        SEL_GET => out[0] = root.get(caller, u32_arg(a[0])?, u32_arg(a[1])?)?,
        SEL_WRITE => root.write(vm, env, caller, u32_arg(a[0])?, a[1], a[2], a[3])?,
        SEL_READ => root.read(vm, env, caller, u32_arg(a[0])?, a[1], a[2], a[3])?,
        SEL_SET_PURGEABLE => return Err(Fail::Unsupported("iosurface_set_purgeable")),
        SEL_SET_VALUE => return Err(Fail::Unsupported("iosurface_set_value")),
        SEL_COPY_VALUE => return Err(Fail::Unsupported("iosurface_copy_value")),
        _ => return Err(Fail::Unsupported("iosurface_selector")),
    }
    Ok(())
}
