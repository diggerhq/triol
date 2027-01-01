/* Tirol R01 (original): arm64 macOS pages are 16 KiB (docs/contracts.md). */
#ifndef _TIROL_MACH_VM_PARAM_H
#define _TIROL_MACH_VM_PARAM_H
#define PAGE_MAX_SHIFT 14
#define PAGE_MAX_SIZE (1UL << PAGE_MAX_SHIFT)
#define PAGE_MAX_MASK (PAGE_MAX_SIZE - 1)
#define PAGE_MIN_SHIFT 12
#define PAGE_MIN_SIZE (1UL << PAGE_MIN_SHIFT)
#define PAGE_MIN_MASK (PAGE_MIN_SIZE - 1)
#define PAGE_SHIFT PAGE_MAX_SHIFT
#define PAGE_SIZE PAGE_MAX_SIZE
#define PAGE_MASK PAGE_MAX_MASK
#define I386_PGBYTES 4096
/* Tirol profile is non-arm64e arm64 (docs/abi.md). objc4 compiles that
   profile with a 36-bit non-pointer-isa class field (isa.h ISA_MASK
   0x0000000ffffffff8) and static_asserts that every user address fits, so the
   libobjc build assumes the embedded-arm64 bound: user VA below 0xFC0000000
   (63 GiB). A guest that maps images above it breaks class pointers; R01
   reports this as an open interface question for the kernel/loader. */
#define MACH_VM_MIN_ADDRESS ((unsigned long long)0)
#define MACH_VM_MAX_ADDRESS ((unsigned long long)0x0000000FC0000000ULL)
#define VM_MIN_ADDRESS ((unsigned long)MACH_VM_MIN_ADDRESS)
#define VM_MAX_ADDRESS ((unsigned long)MACH_VM_MAX_ADDRESS)
#endif
