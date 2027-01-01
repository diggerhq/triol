// L01 guest TLV runtime: thunks. Original code, Apache-2.0.
// Builds as ELF (test harness) and as Mach-O (the guest libSystem), see SYM/ADDR.
#include "tlv.h"

#if defined(__MACH__)
#define SYM(x) _##x
        .macro  FUNC name
        .globl  _\name
        .p2align 2
_\name:
        .endm
        .macro  ADDR reg, name
        adrp    \reg, _\name@PAGE
        add     \reg, \reg, _\name@PAGEOFF
        .endm
#else
#define SYM(x) x
        .macro  FUNC name
        .globl  \name
        .type   \name, %function
        .p2align 2
\name:
        .endm
        .macro  ADDR reg, name
        adrp    \reg, \name
        add     \reg, \reg, :lo12:\name
        .endm
#endif
        .text

// void *tlv_get_addr(desc *x0)
// Fast path: two loads and an add, touching only x16 and x17. Slow path (first access
// on this thread): save x1-x15, fp and lr, allocate the thread's block in C (built with
// -mgeneral-regs-only -ffixed-x18, so q registers and x18 are untouched; x19-x28 are
// callee-saved by the C ABI), restore.
FUNC tlv_get_addr
        ldr     x16, [x0, #8]               // key
        mrs     x17, TPIDRRO_EL0            // TSD base, 0 on the initial thread
        cbz     x17, 2f
1:      ldr     x17, [x17, x16, lsl #3]     // this thread's block for the key
        cbz     x17, 3f
        ldr     x16, [x0, #16]              // offset
        add     x0, x17, x16
        ret
2:      ADDR x17, tlv_initial_tsd
        b       1b
3:      stp     x29, x30, [sp, #-144]!
        mov     x29, sp
        stp     x1, x2, [sp, #16]
        stp     x3, x4, [sp, #32]
        stp     x5, x6, [sp, #48]
        stp     x7, x8, [sp, #64]
        stp     x9, x10, [sp, #80]
        stp     x11, x12, [sp, #96]
        stp     x13, x14, [sp, #112]
        str     x15, [sp, #128]
        bl      SYM(tlv_slow)               // x0 = desc in, variable address out
        ldp     x1, x2, [sp, #16]
        ldp     x3, x4, [sp, #32]
        ldp     x5, x6, [sp, #48]
        ldp     x7, x8, [sp, #64]
        ldp     x9, x10, [sp, #80]
        ldp     x11, x12, [sp, #96]
        ldp     x13, x14, [sp, #112]
        ldr     x15, [sp, #128]
        ldp     x29, x30, [sp], #144
        ret

// A descriptor whose image was never registered. Never returns.
FUNC _tlv_bootstrap
        mov     x16, #TLV_STOP_UNBOUND
        brk     #TLV_BRK_STOP
        b       SYM(_tlv_bootstrap)
