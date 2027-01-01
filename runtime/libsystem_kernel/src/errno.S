// L04 libsystem_kernel: the cerror path and per-thread errno. Apache-2.0, original code.
//
// Every generated BSD stub is   movz x16,#n ; svc #0x80 ; b.hs <cerror> ; ret
// (A02 facts: carry set on failure with a positive errno in x0). The stub branches here
// without linking, so x30 still holds the stub's caller and `ret` returns straight to it.
//
// Per-thread errno follows Darwin's TSD layout (docs/decisions.md, 2027-01-01 TSD row, L04-1):
//   TPIDRRO_EL0 points at the thread's TSD, an array of 64-bit words. Slot 1 (offset 8)
//   holds an int* to the thread's errno, written by libpthread (L06). This library only
//   reads the slot and stores through it; it never writes the slot itself.
//   Fallback: when TPIDRRO_EL0 is 0 (a launch without a TSD) or slot 1 is still NULL (a
//   launch TSD seeded before libpthread runs), errno is a private static word in this image.
// The MIG reply port (slot 2, a value) is handled in mach_msg.c and is unchanged.
//
// Only x0 and x9 are clobbered (caller-saved). _cerror and _cerror_nocancel are the same
// here: Tirol has no pthread cancellation yet.
//
// L04_MUTANT_ERRNO_IN_SLOT (negative control, tools/mutants.py only): store the errno value
// into slot 1 itself and return the slot's address, the pre-L04-1 layout.

        .text
        .p2align 2
        .globl _cerror
        .globl _cerror_nocancel
_cerror:
_cerror_nocancel:
        mrs     x9, TPIDRRO_EL0
        cbz     x9, 1f
#ifdef L04_MUTANT_ERRNO_IN_SLOT
        add     x9, x9, #8
#else
        ldr     x9, [x9, #8]            // slot 1: int *errno
        cbz     x9, 1f
#endif
        b       2f
1:      adrp    x9, _l04_errno_main@PAGE
        add     x9, x9, _l04_errno_main@PAGEOFF
2:      str     w0, [x9]
        mov     x0, #-1
        ret

        .p2align 2
        .globl ___error
___error:
        mrs     x0, TPIDRRO_EL0
        cbz     x0, 1f
#ifdef L04_MUTANT_ERRNO_IN_SLOT
        add     x0, x0, #8
        ret
#else
        ldr     x0, [x0, #8]            // slot 1: int *errno
        cbz     x0, 1f
        ret
#endif
1:      adrp    x0, _l04_errno_main@PAGE
        add     x0, x0, _l04_errno_main@PAGEOFF
        ret

        .data
        .p2align 3
        .private_extern _l04_errno_main
_l04_errno_main:
        .long   0
        .private_extern _l04_reply_port_main
_l04_reply_port_main:
        .long   0
