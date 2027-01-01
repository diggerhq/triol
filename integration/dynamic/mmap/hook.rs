// Included after the C06 console macros. The single vCPU enters callbacks
// synchronously inside run_user. No reference across a callback or a switch.
use super::*;
use tirol_traps::frame::SPSR_C;
use tirol_vmapi::{
    errno::EINVAL,
    vm::{flags::*, Env, Vm},
    Fail,
};

pub struct State<'a> {
    pub vm: Vm<SLOTS>,
    baseline: usize,
    pools: B01<'a, Lin, Cpu, FrameAllocator<USER_FRAMES>, FrameAllocator<TABLE_FRAMES>>,
}

impl<'a> State<'a> {
    pub fn new(space: AddressSpace<SLOTS>, kernel: &'a mut Kernel<'_>) -> Self {
        Self {
            baseline: space.mapped_pages(),
            vm: Vm::attach(space),
            pools: kernel.b01(),
        }
    }

    fn env<'b>(
        pools: &'b mut B01<'a, Lin, Cpu, FrameAllocator<USER_FRAMES>, FrameAllocator<TABLE_FRAMES>>,
    ) -> Env<'b, Lin, Cpu, FrameAllocator<USER_FRAMES>, FrameAllocator<TABLE_FRAMES>> {
        Env {
            mmu: pools.machine,
            frames: pools.frames,
            tables: pools.tables,
        }
    }

    pub fn dispatch(&mut self, f: &mut TrapFrame, launch: u32) -> bool {
        let [addr, len, prot, flags, fd, offset, ..] = f.x;
        let flags = flags as i32;
        let prot = prot as i32;
        let result = match f.x[16] {
            197 if flags & MAP_ANON == 0 => Err(Fail::Unsupported {
                what: "vm_map_file",
                errno: tirol_vmapi::errno::ENOTSUP,
            }),
            197 if flags & MAP_PRIVATE == 0
                || flags & !(MAP_ANON | MAP_PRIVATE | HINTS) != 0
                || prot & !(PROT_READ | PROT_WRITE) != 0 =>
            {
                Err(Fail::Errno(EINVAL))
            }
            197 => self.vm.mmap(
                Self::env(&mut self.pools),
                addr,
                len,
                prot,
                flags,
                fd as i32,
                offset as i64,
            ),
            // F02 allows holes. An interval starting below this window could
            // otherwise cover a loader page and silently drop anonymous pages.
            73 if addr < self.vm.profile().mmap_base => Err(Fail::Errno(EINVAL)),
            73 => self
                .vm
                .munmap(Self::env(&mut self.pools), addr, len)
                .map(|_| 0),
            74 if prot & !(PROT_READ | PROT_WRITE) != 0 => Err(Fail::Errno(EINVAL)),
            74 => self
                .vm
                .mprotect(self.pools.machine, addr, len, prot)
                .map(|_| 0),
            _ => return false,
        };
        match result {
            Ok(value) => {
                f.x[0] = value;
                f.spsr_el1 &= !SPSR_C;
            }
            Err(e) => {
                if let Some(tag) = e.unsupported() {
                    if tag == "vm_map_file" {
                        out!("T0 UNSUPPORTED {launch} vm_map_file_{flags:08x}");
                    } else {
                        out!("T0 UNSUPPORTED {launch} {tag}");
                    }
                }
                f.x[0] = e.errno() as u64;
                f.spsr_el1 |= SPSR_C;
            }
        }
        true
    }

    pub fn finish(mut self) -> AddressSpace<SLOTS> {
        let p = *self.vm.profile();
        if self.vm.stats().pages_mapped != 0 && !cfg!(feature = "neg-mmap-leak") {
            self.vm
                .munmap(
                    Self::env(&mut self.pools),
                    p.mmap_base,
                    p.user_max - p.mmap_base,
                )
                .unwrap();
        }
        let left = self.vm.space().mapped_pages() - self.baseline;
        let stats = self.vm.stats();
        diag!(
            "TIROL DIAG MMAP mapped={} unmapped={} left={left}",
            stats.pages_mapped,
            stats.pages_unmapped
        );
        if left != 0 || stats.pages_mapped != stats.pages_unmapped {
            out!("T0 PANIC mmap_pages_{left}");
        }
        self.vm.detach()
    }
}
