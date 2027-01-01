// C05 user-mode startup entry (the guest interpreter, store path /usr/lib/dyld).
// Original code, Apache-2.0. Entered at EL0 by the kernel with x0 = handoff VA,
// sp = argument block (argc), every other general register zero. Never returns.
        .text
        .globl  __tirol_start
        .p2align 2
__tirol_start:
        mov     x29, #0                 // frame chain ends here
        mov     x30, #0
        mov     x1, sp
        tst     x1, #0xf                // the kernel must hand over a 16-byte aligned sp
        b.ne    1f
        bl      _tstart_c               // (handoff, block); never returns
1:      mov     x0, #109                // misaligned entry stack: raw exit 109
        mov     x16, #1
        svc     #0x80
        brk     #0xc05

// Raw BSD exit (A02 convention). Used only when no C library exit is bound.
        .globl  _tstart_raw_exit
        .p2align 2
_tstart_raw_exit:
        mov     x16, #1
        svc     #0x80
        brk     #0xc05

// Call main(argc, argv, envp, apple) with main's address in x4. main returns to the
// exported label below, so its return address is a symbol of this image rather than
// an offset the C compiler happens to choose.
        .globl  _tstart_call_main
        .p2align 2
_tstart_call_main:
        stp     x29, x30, [sp, #-16]!
        mov     x29, sp
        blr     x4
        .globl  _tstart_main_ret
_tstart_main_ret:
        ldp     x29, x30, [sp], #16
        ret

// L01-1 stop for a missing registration export or a rejected batch.
#include "../../tlv/guest/tlv.h"
        .globl _tstart_unregistered
        .p2align 2
_tstart_unregistered:
        mov     x16, #TLV_STOP_UNBOUND
        brk     #TLV_BRK_STOP
        b       _tstart_unregistered
