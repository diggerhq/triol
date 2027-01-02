//! The IOSurface service: surfaces, per-task handles, locks, seeds and ports.
//!
//! Ownership: a surface owns one K02 memory entry. A *handle* is one task's hold on a
//! surface: one shared mapping of the entry in the task's map, a use count, and the locks
//! that task holds. A surface lives while any handle refers to it or while its port
//! exists; the port goes away only through [`Root::no_senders`] (the F04 notification
//! hook) or [`Root::teardown`].
//!
//! Ports: the service is a task in F04's IPC model. A surface port is a receive right in
//! that task; `create_port` hands the caller a send right. `lookup_port` resolves a
//! caller's name by copying a send right back into the service space, where F04 merges
//! it into the receive right's name when (and only when) it is the same port.

use crate::abi::*;
use crate::format::{Layout, LayoutErr};
use tirol_mach::abi::RIGHT_RECEIVE;
use tirol_mach::{Ipc, TaskId};
use tirol_machvm::abi::{
    vm_make_tag, KERN_NO_SPACE, KERN_RESOURCE_SHORTAGE, MAP_MEM_NAMED_CREATE, VM_FLAGS_ANYWHERE,
    VM_INHERIT_SHARE, VM_PROT_DEFAULT,
};
use tirol_machvm::{EntryId, Env, Fail as VmFail, MapId, Vm};
use tirol_memory::FrameSource;
use tirol_mmu::{Arch, Memory};

pub const MAX_SURFACES: usize = 8;
pub const MAX_HANDLES: usize = 16;
/// Kernel bounce buffer for `write` and `read`.
const CHUNK: usize = 256;

/// Why a call did not succeed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// The IOReturn the caller sees.
    Io(IoReturn),
    /// Not implemented: the kernel emits `T0 UNSUPPORTED <launch> <what>` and the caller
    /// sees kIOReturnUnsupported.
    Unsupported(&'static str),
    /// K02 refused the memory operation.
    Vm(VmFail),
}

impl Fail {
    pub fn ret(self) -> IoReturn {
        match self {
            Fail::Io(k) => k,
            Fail::Unsupported(_) => K_IO_RETURN_UNSUPPORTED,
            Fail::Vm(VmFail::Kern(KERN_RESOURCE_SHORTAGE | KERN_NO_SPACE)) => K_IO_RETURN_NO_MEMORY,
            Fail::Vm(VmFail::Kern(_)) => K_IO_RETURN_VM_ERROR,
            Fail::Vm(VmFail::Unsupported(_)) => K_IO_RETURN_UNSUPPORTED,
            Fail::Vm(VmFail::Hw(_)) => K_IO_RETURN_INTERNAL_ERROR,
        }
    }
    /// The `T0 UNSUPPORTED` tag, if this failure is an unimplemented path.
    pub fn unsupported(self) -> Option<&'static str> {
        match self {
            Fail::Unsupported(w) | Fail::Vm(VmFail::Unsupported(w)) => Some(w),
            _ => None,
        }
    }
}

impl From<VmFail> for Fail {
    fn from(f: VmFail) -> Fail {
        Fail::Vm(f)
    }
}

pub type Ret<T> = core::result::Result<T, Fail>;

const fn io<T>(k: IoReturn) -> Ret<T> {
    Err(Fail::Io(k))
}

/// The calling task: its IPC space and its K02 map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caller {
    pub task: TaskId,
    pub map: MapId,
}

/// Creation properties (`kIOSurfaceWidth`, `Height`, `PixelFormat`, `BytesPerRow`,
/// `AllocSize`, `IsGlobal`). 0 for `bytes_per_row` or `alloc_size` means "choose".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub width: u32,
    pub height: u32,
    pub pixel_format: u32,
    pub bytes_per_row: u64,
    pub flags: u32,
    pub alloc_size: u64,
}

#[derive(Debug, Clone, Copy)]
struct Surface {
    id: u32,
    layout: Layout,
    entry: EntryId,
    global: bool,
    /// Receive-right name in the service space.
    port: Option<u32>,
    seed: u32,
}

#[derive(Debug, Clone, Copy)]
struct Handle {
    task: TaskId,
    map: MapId,
    surface: u8,
    addr: u64,
    uses: u32,
    /// Read-only and read-write locks this task holds.
    ro: u32,
    rw: u32,
}

pub struct Root {
    server: TaskId,
    next_id: u32,
    surfaces: [Option<Surface>; MAX_SURFACES],
    handles: [Option<Handle>; MAX_HANDLES],
}

/// Reborrow an `Env` for one more K02 call.
fn re<'b, M, A, F, T>(e: &'b mut Env<'_, M, A, F, T>) -> Env<'b, M, A, F, T> {
    Env {
        mmu: e.mmu,
        frames: &mut *e.frames,
        tables: &mut *e.tables,
    }
}

impl Root {
    /// The service with its own IPC space in `ipc` (where surface ports live).
    pub fn new(ipc: &mut Ipc) -> Ret<Root> {
        let server = ipc
            .create_task()
            .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
        Ok(Root {
            server,
            next_id: 1,
            surfaces: [None; MAX_SURFACES],
            handles: [None; MAX_HANDLES],
        })
    }

    /// The IPC space holding surface receive rights.
    pub fn server(&self) -> TaskId {
        self.server
    }
    pub fn live_surfaces(&self) -> usize {
        self.surfaces.iter().flatten().count()
    }
    pub fn live_handles(&self) -> usize {
        self.handles.iter().flatten().count()
    }
    pub fn layout(&self, id: u32) -> Option<Layout> {
        Some(self.surfaces[self.slot(id)?]?.layout)
    }
    /// Where `task` has `id` mapped, and its use count.
    pub fn mapping(&self, task: TaskId, id: u32) -> Option<(u64, u32)> {
        let h = self.handles[self.handle(task, id)?]?;
        Some((h.addr, h.uses))
    }

    fn slot(&self, id: u32) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|s| s.is_some_and(|s| s.id == id))
    }

    fn handle(&self, task: TaskId, id: u32) -> Option<usize> {
        let s = self.slot(id)? as u8;
        self.handles
            .iter()
            .position(|h| h.is_some_and(|h| h.task == task && h.surface == s))
    }

    fn held(&self, c: Caller, id: u32) -> Ret<(usize, usize)> {
        let h = self
            .handle(c.task, id)
            .ok_or(Fail::Io(K_IO_RETURN_NOT_FOUND))?;
        Ok((h, self.handles[h].expect("live").surface as usize))
    }

    fn surf(&mut self, s: usize) -> &mut Surface {
        self.surfaces[s].as_mut().expect("live surface")
    }

    fn hand(&mut self, h: usize) -> &mut Handle {
        self.handles[h].as_mut().expect("live handle")
    }

    fn new_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if self.slot(id).is_none() {
                return id;
            }
        }
    }

    /// Map surface `s` into the caller's map and record the handle.
    fn map_into<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        s: usize,
    ) -> Ret<u64> {
        let h = self
            .handles
            .iter()
            .position(|h| h.is_none())
            .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
        let sf = self.surfaces[s].expect("live surface");
        let addr = vm.map_entry(
            env,
            c.map,
            0,
            sf.layout.alloc_size,
            0,
            VM_FLAGS_ANYWHERE | vm_make_tag(VM_MEMORY_IOSURFACE),
            Some(sf.entry),
            0,
            false,
            VM_PROT_DEFAULT,
            VM_PROT_DEFAULT,
            VM_INHERIT_SHARE,
        )?;
        self.handles[h] = Some(Handle {
            task: c.task,
            map: c.map,
            surface: s as u8,
            addr,
            uses: 1,
            ro: 0,
            rw: 0,
        });
        Ok(addr)
    }

    /// One more use of surface `s` by the caller: the existing mapping, or a new one.
    fn attach<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        s: usize,
    ) -> Ret<u64> {
        let found = self
            .handles
            .iter()
            .position(|h| h.is_some_and(|h| h.task == c.task && h.surface as usize == s));
        match found {
            Some(h) => {
                let hd = self.hand(h);
                hd.uses = hd
                    .uses
                    .checked_add(1)
                    .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
                Ok(hd.addr)
            }
            None => self.map_into(vm, env, c, s),
        }
    }

    /// `IOSurfaceCreate`: a new surface mapped into the caller. Returns (id, address).
    pub fn create<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        spec: &Spec,
    ) -> Ret<(u32, u64)> {
        let mut env = env;
        if spec.flags & !CREATE_GLOBAL != 0 {
            return io(K_IO_RETURN_BAD_ARGUMENT);
        }
        let layout = Layout::new(
            spec.width,
            spec.height,
            spec.pixel_format,
            spec.bytes_per_row,
            spec.alloc_size,
        )
        .map_err(|e| match e {
            LayoutErr::Bad => Fail::Io(K_IO_RETURN_BAD_ARGUMENT),
            LayoutErr::UnknownFormat => Fail::Unsupported("iosurface_pixel_format"),
            LayoutErr::PlanarRowBytes => Fail::Unsupported("iosurface_planar_row_bytes"),
        })?;
        let s = self
            .surfaces
            .iter()
            .position(|s| s.is_none())
            .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
        if self.handles.iter().all(|h| h.is_some()) {
            return io(K_IO_RETURN_NO_RESOURCES);
        }
        let (entry, _) = vm.make_memory_entry(
            re(&mut env),
            c.map,
            layout.alloc_size,
            0,
            VM_PROT_DEFAULT | MAP_MEM_NAMED_CREATE,
        )?;
        let id = self.new_id();
        self.surfaces[s] = Some(Surface {
            id,
            layout,
            entry,
            global: spec.flags & CREATE_GLOBAL != 0,
            port: None,
            seed: 0,
        });
        match self.map_into(vm, re(&mut env), c, s) {
            Ok(addr) => Ok((id, addr)),
            Err(e) => {
                self.surfaces[s] = None;
                vm.entry_release(env, entry)?;
                Err(e)
            }
        }
    }

    /// `IOSurfaceLookup`: the caller's own surfaces, or any global one.
    pub fn lookup<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        id: u32,
    ) -> Ret<u64> {
        let s = self.slot(id).ok_or(Fail::Io(K_IO_RETURN_NOT_FOUND))?;
        // A non-global surface is invisible by id to tasks that do not hold it.
        if !self.surf(s).global && self.handle(c.task, id).is_none() {
            return io(K_IO_RETURN_NOT_FOUND);
        }
        self.attach(vm, env, c, s)
    }

    /// `CFRelease` of the caller's last reference: drop one use; the last one unmaps and
    /// drops the task's locks.
    pub fn release<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        id: u32,
    ) -> Ret<()> {
        let (h, s) = self.held(c, id)?;
        let hd = self.hand(h);
        hd.uses -= 1;
        if hd.uses > 0 {
            return Ok(());
        }
        let mut env = env;
        self.detach(vm, re(&mut env), h)?;
        self.maybe_free(vm, env, s)
    }

    fn detach<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        h: usize,
    ) -> Ret<()> {
        let hd = self.handles[h].expect("live handle");
        let size = self.surf(hd.surface as usize).layout.alloc_size;
        self.handles[h] = None;
        vm.deallocate(env, hd.map, hd.addr, size)?;
        Ok(())
    }

    fn maybe_free<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        s: usize,
    ) -> Ret<()> {
        let used = self
            .handles
            .iter()
            .any(|h| h.is_some_and(|h| h.surface as usize == s));
        let sf = self.surfaces[s].expect("live surface");
        if used || sf.port.is_some() {
            return Ok(());
        }
        self.surfaces[s] = None;
        vm.entry_release(env, sf.entry)?;
        Ok(())
    }

    /// `IOSurfaceLock`. Returns the seed.
    pub fn lock(&mut self, c: Caller, id: u32, options: u32) -> Ret<u32> {
        if options & !LOCK_OPTIONS != 0 {
            return io(K_IO_RETURN_BAD_ARGUMENT);
        }
        let (h, s) = self.held(c, id)?;
        let hd = self.hand(h);
        let n = if options & K_IOSURFACE_LOCK_READ_ONLY != 0 {
            &mut hd.ro
        } else {
            &mut hd.rw
        };
        *n = n.checked_add(1).ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
        Ok(self.surf(s).seed)
    }

    /// `IOSurfaceUnlock`. The read-only bit must match a lock this task holds; releasing
    /// a read-write lock bumps the seed. Returns the seed.
    pub fn unlock(&mut self, c: Caller, id: u32, options: u32) -> Ret<u32> {
        if options & !LOCK_OPTIONS != 0 {
            return io(K_IO_RETURN_BAD_ARGUMENT);
        }
        let (h, s) = self.held(c, id)?;
        let hd = self.hand(h);
        let ro = options & K_IOSURFACE_LOCK_READ_ONLY != 0;
        let n = if ro { &mut hd.ro } else { &mut hd.rw };
        if *n == 0 {
            return io(K_IO_RETURN_BAD_ARGUMENT);
        }
        *n -= 1;
        let sf = self.surf(s);
        if !ro {
            sf.seed = sf.seed.wrapping_add(1);
        }
        Ok(sf.seed)
    }

    /// Whether any task holds a read-only lock on surface slot `s`.
    fn read_only_locked(&self, s: usize) -> bool {
        self.handles
            .iter()
            .any(|h| h.is_some_and(|h| h.surface as usize == s && h.ro > 0))
    }

    /// `IOSurfaceCreateMachPort`: a send right to the surface's port, named in the caller.
    pub fn create_port(&mut self, ipc: &mut Ipc, c: Caller, id: u32) -> Ret<u32> {
        let (_, s) = self.held(c, id)?;
        let name = match self.surf(s).port {
            Some(n) => n,
            None => {
                let n = ipc
                    .alloc_receive(self.server)
                    .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))?;
                self.surf(s).port = Some(n);
                n
            }
        };
        ipc.insert_send(self.server, name, c.task)
            .ok_or(Fail::Io(K_IO_RETURN_NO_RESOURCES))
    }

    /// `IOSurfaceLookupFromMachPort`: the surface whose port `name` names in the caller,
    /// mapped into the caller. Returns (id, address). The caller keeps its right.
    pub fn lookup_port<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        ipc: &mut Ipc,
        c: Caller,
        name: u32,
    ) -> Ret<(u32, u64)> {
        // A send right copied into the service space lands on the receive right's own
        // name exactly when it is that port. Drop it again either way.
        let mine = ipc
            .insert_send(c.task, name, self.server)
            .ok_or(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))?;
        let found = self
            .surfaces
            .iter()
            .position(|s| s.is_some_and(|s| s.port == Some(mine)));
        ipc.deallocate(self.server, mine);
        let s = found.ok_or(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))?;
        let id = self.surf(s).id;
        Ok((id, self.attach(vm, env, c, s)?))
    }

    /// F04 no-senders hook for the surface's port: destroy the port and free the surface
    /// if no task holds it.
    pub fn no_senders<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        ipc: &mut Ipc,
        id: u32,
    ) -> Ret<()> {
        let s = self.slot(id).ok_or(Fail::Io(K_IO_RETURN_NOT_FOUND))?;
        if let Some(n) = self.surf(s).port.take() {
            ipc.mod_refs(self.server, n, RIGHT_RECEIVE, -1);
        }
        self.maybe_free(vm, env, s)
    }

    /// Property read (`IOSurfaceGetWidth`, `…OfPlane`, `GetSeed`, …). `key` is
    /// `KEY_* | plane << KEY_PLANE_SHIFT`.
    pub fn get(&self, c: Caller, id: u32, key: u32) -> Ret<u64> {
        let (_, s) = self.held(c, id)?;
        let sf = self.surfaces[s].expect("live surface");
        sf.layout
            .get(key, sf.seed)
            .ok_or(Fail::Io(K_IO_RETURN_BAD_ARGUMENT))
    }

    fn range(&self, s: usize, offset: u64, len: u64) -> Ret<()> {
        let size = self.surfaces[s].expect("live surface").layout.alloc_size;
        match offset.checked_add(len) {
            Some(end) if end <= size => Ok(()),
            _ => io(K_IO_RETURN_BAD_ARGUMENT),
        }
    }

    /// Kernel copy of `len` caller bytes at `src` into the surface at `offset`. Refused
    /// with kIOReturnNotPermitted while any task holds a read-only lock.
    #[allow(clippy::too_many_arguments)]
    pub fn write<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        id: u32,
        offset: u64,
        src: u64,
        len: u64,
    ) -> Ret<()> {
        let (h, s) = self.held(c, id)?;
        if self.read_only_locked(s) {
            return io(K_IO_RETURN_NOT_PERMITTED);
        }
        self.range(s, offset, len)?;
        let dst = self.hand(h).addr + offset;
        self.bounce(vm, env, c.map, src, dst, len)
    }

    /// Kernel copy of `len` surface bytes at `offset` to the caller's `dst`.
    #[allow(clippy::too_many_arguments)]
    pub fn read<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        c: Caller,
        id: u32,
        offset: u64,
        dst: u64,
        len: u64,
    ) -> Ret<()> {
        let (h, s) = self.held(c, id)?;
        self.range(s, offset, len)?;
        let src = self.hand(h).addr + offset;
        self.bounce(vm, env, c.map, src, dst, len)
    }

    /// Copy within one map through a kernel buffer, with the map's permissions.
    fn bounce<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        src: u64,
        dst: u64,
        len: u64,
    ) -> Ret<()> {
        let mut env = env;
        let mut buf = [0u8; CHUNK];
        let mut done = 0u64;
        while done < len {
            let n = (len - done).min(CHUNK as u64) as usize;
            vm.copy_in(re(&mut env), map, src + done, &mut buf[..n])?;
            vm.copy_out(re(&mut env), map, dst + done, &buf[..n])?;
            done += n as u64;
        }
        Ok(())
    }

    /// A task is exiting: drop every handle it holds (its mappings and locks) before its
    /// map is destroyed. Surfaces nobody else holds are freed.
    pub fn task_exit<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        task: TaskId,
    ) -> Ret<()> {
        let mut env = env;
        for h in 0..MAX_HANDLES {
            let Some(hd) = self.handles[h] else { continue };
            if hd.task != task {
                continue;
            }
            self.detach(vm, re(&mut env), h)?;
            self.maybe_free(vm, re(&mut env), hd.surface as usize)?;
        }
        Ok(())
    }

    /// Service shutdown: every handle, port and surface goes.
    pub fn teardown<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        vm: &mut Vm,
        env: Env<'_, M, A, F, T>,
        ipc: &mut Ipc,
    ) -> Ret<()> {
        let mut env = env;
        for h in 0..MAX_HANDLES {
            if self.handles[h].is_some() {
                self.detach(vm, re(&mut env), h)?;
            }
        }
        for s in 0..MAX_SURFACES {
            if let Some(sf) = self.surfaces[s] {
                if let Some(n) = sf.port {
                    ipc.mod_refs(self.server, n, RIGHT_RECEIVE, -1);
                }
                self.surfaces[s] = None;
                vm.entry_release(re(&mut env), sf.entry)?;
            }
        }
        Ok(())
    }
}
