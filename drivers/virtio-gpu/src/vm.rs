//! The slice of K02's Mach VM interface M01 needs to map blob resources into guest tasks.
//!
//! STUB (see README `## Stubs`). K02 (`kernel/machvm`) is merged but cannot make a memory entry over existing physical pages. [`MachVm`] is
//! the shape M01 calls: `mach_make_memory_entry_64` over physical pages, then `mach_vm_map`
//! of that entry into a task. [`StubVm`] only records the entries and mappings and translates
//! task addresses back to physical ones; the harness runs with the MMU off, so no page table
//! changes. When K02 lands, implement `MachVm` over it and delete `StubVm`.

/// VM_PROT_* bits.
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmError {
    /// Not page aligned, zero length or overflowing (KERN_INVALID_ARGUMENT).
    Invalid,
    /// The requested protection exceeds the entry's (KERN_PROTECTION_FAILURE).
    Protection,
    /// No room in the stub's tables or the task window (KERN_NO_SPACE).
    NoSpace,
}

/// A named memory entry: a send right on physical pages in the real kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub pa: u64,
    pub len: u64,
    pub max_prot: u32,
}

pub trait MachVm {
    /// `mach_make_memory_entry_64` over `len` bytes of physical memory at `pa`.
    fn make_memory_entry(&mut self, pa: u64, len: u64, max_prot: u32) -> Result<Entry, VmError>;
    /// `mach_vm_map(task, anywhere, entry, prot)`; returns the task address.
    fn map(&mut self, task: u32, e: &Entry, prot: u32) -> Result<u64, VmError>;
}

pub const PAGE: u64 = 16 * 1024;
/// Where the stub places task mappings (inside a 64-bit user address space).
pub const TASK_WINDOW: u64 = 0x0000_0003_0000_0000;
const SLOTS: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
struct Mapping {
    task: u32,
    va: u64,
    pa: u64,
    len: u64,
    prot: u32,
}

/// Records entries and mappings only. Not a kernel implementation.
#[derive(Default)]
pub struct StubVm {
    entries: u32,
    maps: [Option<Mapping>; SLOTS],
    next_va: u64,
}

impl StubVm {
    pub const fn new() -> Self {
        Self {
            entries: 0,
            maps: [None; SLOTS],
            next_va: TASK_WINDOW,
        }
    }

    /// The physical address behind `task`'s `va` if mapped with at least `prot`.
    pub fn translate(&self, task: u32, va: u64, prot: u32) -> Result<u64, VmError> {
        for m in self.maps.iter().flatten() {
            if m.task == task && va >= m.va && va - m.va < m.len {
                if m.prot & prot != prot {
                    return Err(VmError::Protection);
                }
                return Ok(m.pa + (va - m.va));
            }
        }
        Err(VmError::Invalid)
    }
}

impl MachVm for StubVm {
    fn make_memory_entry(&mut self, pa: u64, len: u64, max_prot: u32) -> Result<Entry, VmError> {
        // Physical pages are 4 KiB granular on virtio-gpu; the task mapping rounds to 16 KiB.
        if len == 0 || pa % 4096 != 0 || len % 4096 != 0 || pa.checked_add(len).is_none() {
            return Err(VmError::Invalid);
        }
        self.entries += 1;
        Ok(Entry {
            id: self.entries,
            pa,
            len,
            max_prot,
        })
    }

    fn map(&mut self, task: u32, e: &Entry, prot: u32) -> Result<u64, VmError> {
        if prot & !e.max_prot != 0 {
            return Err(VmError::Protection);
        }
        let span = e.len.div_ceil(PAGE) * PAGE;
        let slot = self
            .maps
            .iter_mut()
            .find(|m| m.is_none())
            .ok_or(VmError::NoSpace)?;
        let va = self.next_va;
        self.next_va = va.checked_add(span + PAGE).ok_or(VmError::NoSpace)?; // guard page
        *slot = Some(Mapping {
            task,
            va,
            pa: e.pa,
            len: e.len,
            prot,
        });
        Ok(va)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_translate_and_protect() {
        let mut vm = StubVm::new();
        let e = vm
            .make_memory_entry(0x4100_0000, 0x4000, PROT_READ | PROT_WRITE)
            .unwrap();
        let va = vm.map(7, &e, PROT_READ | PROT_WRITE).unwrap();
        assert_eq!(vm.translate(7, va + 0x10, PROT_WRITE), Ok(0x4100_0010));
        assert_eq!(vm.translate(8, va, PROT_READ), Err(VmError::Invalid));
        assert_eq!(
            vm.translate(7, va + 0x4000, PROT_READ),
            Err(VmError::Invalid)
        );
        let ro = vm
            .make_memory_entry(0x4200_0000, 0x1000, PROT_READ)
            .unwrap();
        assert_eq!(vm.map(7, &ro, PROT_WRITE), Err(VmError::Protection));
        let rva = vm.map(7, &ro, PROT_READ).unwrap();
        assert_eq!(vm.translate(7, rva, PROT_WRITE), Err(VmError::Protection));
        assert_eq!(
            vm.make_memory_entry(0x4200_0001, 0x1000, PROT_READ),
            Err(VmError::Invalid)
        );
    }
}
