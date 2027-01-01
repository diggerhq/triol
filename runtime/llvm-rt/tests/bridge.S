// Preserve LR across the throwing call. Identical instructions in both cases.
// No frame pointer chain that could bypass missing unwind metadata.
.text
.p2align 2
.globl _bridge
_bridge:
#ifndef NO_UNWIND
.cfi_startproc
#endif
    str x30, [sp, #-16]!
#ifndef NO_UNWIND
    .cfi_def_cfa_offset 16
    .cfi_offset x30, -16
#endif
    bl _raise_value
    ldr x30, [sp], #16
    ret
#ifndef NO_UNWIND
.cfi_endproc
#endif
