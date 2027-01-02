//! Mach VM interface values. Facts from the pinned xnu-12377.121.6 headers (see
//! PROVENANCE.json); each group names its header.

// kern_return.h
pub const KERN_SUCCESS: u32 = 0;
pub const KERN_INVALID_ADDRESS: u32 = 1;
pub const KERN_PROTECTION_FAILURE: u32 = 2;
pub const KERN_NO_SPACE: u32 = 3;
pub const KERN_INVALID_ARGUMENT: u32 = 4;
pub const KERN_FAILURE: u32 = 5;
pub const KERN_RESOURCE_SHORTAGE: u32 = 6;
pub const KERN_NO_ACCESS: u32 = 8;
pub const KERN_INVALID_RIGHT: u32 = 17;
pub const KERN_INVALID_VALUE: u32 = 18;
pub const KERN_NOT_SUPPORTED: u32 = 46;
/// message.h, returned by the kernelrpc traps when `target` is not the caller's task.
pub const MACH_SEND_INVALID_DEST: u32 = 0x1000_0003;

// syscall_sw.c: trap indices (x16 = -index).
pub const TRAP_VM_ALLOCATE: u32 = 10;
pub const TRAP_VM_PURGABLE_CONTROL: u32 = 11;
pub const TRAP_VM_DEALLOCATE: u32 = 12;
pub const TRAP_VM_PROTECT: u32 = 14;
pub const TRAP_VM_MAP: u32 = 15;

// vm_prot.h
pub const VM_PROT_NONE: u32 = 0;
pub const VM_PROT_READ: u32 = 1;
pub const VM_PROT_WRITE: u32 = 2;
pub const VM_PROT_EXECUTE: u32 = 4;
pub const VM_PROT_DEFAULT: u32 = VM_PROT_READ | VM_PROT_WRITE;
pub const VM_PROT_ALL: u32 = 7;
pub const VM_PROT_COPY: u32 = 0x10;

// vm_inherit.h
pub const VM_INHERIT_SHARE: u32 = 0;
pub const VM_INHERIT_COPY: u32 = 1;
pub const VM_INHERIT_NONE: u32 = 2;
pub const VM_INHERIT_DEFAULT: u32 = VM_INHERIT_COPY;

// vm_statistics.h: object ledger tags (independent of map user tags).
pub const VM_LEDGER_TAG_DEFAULT: i32 = 1;
pub const VM_LEDGER_TAG_NETWORK: i32 = 2;
pub const VM_LEDGER_TAG_MEDIA: i32 = 3;
pub const VM_LEDGER_TAG_GRAPHICS: i32 = 4;
pub const VM_LEDGER_TAG_NEURAL: i32 = 5;

// vm_statistics.h: mach_vm_allocate / mach_vm_map flags.
pub const VM_FLAGS_FIXED: u32 = 0x0;
pub const VM_FLAGS_ANYWHERE: u32 = 0x1;
pub const VM_FLAGS_PURGABLE: u32 = 0x2;
pub const VM_FLAGS_4GB_CHUNK: u32 = 0x4;
pub const VM_FLAGS_RANDOM_ADDR: u32 = 0x8;
pub const VM_FLAGS_NO_CACHE: u32 = 0x10;
pub const VM_FLAGS_PERMANENT: u32 = 0x80;
pub const VM_FLAGS_OVERWRITE: u32 = 0x4000;
pub const VM_FLAGS_GUARD_OBJECT_OPTOUT: u32 = 0x40_0000;
pub const VM_FLAGS_SUPERPAGE_MASK: u32 = 0x70000;
pub const VM_FLAGS_RETURN_DATA_ADDR: u32 = 0x10_0000;
pub const VM_FLAGS_RETURN_4K_DATA_ADDR: u32 = 0x80_0000;
pub const VM_FLAGS_ALIAS_MASK: u32 = 0xFF00_0000;
/// Every flag `mach_vm_allocate` accepts; anything else is KERN_INVALID_ARGUMENT.
/// Accepted does not mean implemented: see `vm::check_flags`.
pub const VM_FLAGS_USER_ALLOCATE: u32 = VM_FLAGS_FIXED
    | VM_FLAGS_ANYWHERE
    | VM_FLAGS_PURGABLE
    | VM_FLAGS_4GB_CHUNK
    | VM_FLAGS_RANDOM_ADDR
    | VM_FLAGS_NO_CACHE
    | VM_FLAGS_PERMANENT
    | VM_FLAGS_OVERWRITE
    | VM_FLAGS_GUARD_OBJECT_OPTOUT
    | VM_FLAGS_SUPERPAGE_MASK
    | VM_FLAGS_HW
    | VM_FLAGS_ALIAS_MASK;
/// VM_FLAGS_TPRO | VM_FLAGS_MTE in the pinned header.
pub const VM_FLAGS_HW: u32 = 0x1000 | 0x2000;
/// VM_FLAGS_USER_MAP adds the data-address return flags.
pub const VM_FLAGS_USER_MAP: u32 =
    VM_FLAGS_USER_ALLOCATE | VM_FLAGS_RETURN_4K_DATA_ADDR | VM_FLAGS_RETURN_DATA_ADDR;

/// `VM_MAKE_TAG(tag)`.
pub const fn vm_make_tag(tag: u8) -> u32 {
    (tag as u32) << 24
}

// vm_statistics.h: user tags.
pub const VM_MEMORY_MALLOC: u8 = 1;
pub const VM_MEMORY_MALLOC_SMALL: u8 = 2;
pub const VM_MEMORY_MALLOC_LARGE: u8 = 3;
pub const VM_MEMORY_MALLOC_HUGE: u8 = 4;
pub const VM_MEMORY_REALLOC: u8 = 6;
pub const VM_MEMORY_MALLOC_TINY: u8 = 7;
pub const VM_MEMORY_MALLOC_LARGE_REUSABLE: u8 = 8;
pub const VM_MEMORY_MALLOC_LARGE_REUSED: u8 = 9;
pub const VM_MEMORY_MALLOC_NANO: u8 = 11;
pub const VM_MEMORY_MALLOC_MEDIUM: u8 = 12;
pub const VM_MEMORY_MALLOC_PROB_GUARD: u8 = 13;
pub const VM_MEMORY_IOSURFACE: u8 = 88;

// vm_purgable.h
pub const VM_PURGABLE_SET_STATE: u32 = 0;
pub const VM_PURGABLE_GET_STATE: u32 = 1;
pub const VM_PURGABLE_PURGE_ALL: u32 = 2;
pub const VM_PURGABLE_SET_STATE_FROM_KERNEL: u32 = 3;
pub const VM_PURGABLE_NONVOLATILE: u32 = 0;
pub const VM_PURGABLE_VOLATILE: u32 = 1;
pub const VM_PURGABLE_EMPTY: u32 = 2;
pub const VM_PURGABLE_DENY: u32 = 3;
pub const VM_PURGABLE_STATE_MASK: u32 = 3;

// vm_region.h
pub const VM_REGION_BASIC_INFO_64: u32 = 9;
pub const VM_REGION_BASIC_INFO_COUNT_64: u32 = 9;
pub const VM_REGION_EXTENDED_INFO: u32 = 13;
pub const VM_REGION_EXTENDED_INFO_COUNT: u32 = 9;
pub const SM_COW: u8 = 1;
pub const SM_PRIVATE: u8 = 2;
pub const SM_EMPTY: u8 = 3;
pub const SM_SHARED: u8 = 4;
pub const SM_TRUESHARED: u8 = 5;
pub const SM_PRIVATE_ALIASED: u8 = 6;
pub const SM_SHARED_ALIASED: u8 = 7;

// memory_object_types.h: mach_make_memory_entry_64 permission word.
pub const MAP_MEM_PROT_MASK: u32 = 0xFF;
pub const MAP_MEM_NAMED_CREATE: u32 = 0x2_0000;
pub const MAP_MEM_PURGABLE: u32 = 0x4_0000;
pub const MAP_MEM_NAMED_REUSE: u32 = 0x8_0000;
pub const MAP_MEM_USE_DATA_ADDR: u32 = 0x10_0000;
pub const MAP_MEM_VM_COPY: u32 = 0x20_0000;
pub const MAP_MEM_VM_SHARE: u32 = 0x40_0000;
pub const MAP_MEM_4K_DATA_ADDR: u32 = 0x80_0000;
pub const MAP_MEM_FLAGS_MASK: u32 = 0x00FF_FF00;

// exception_types.h
pub const EXC_BAD_ACCESS: u32 = 1;
