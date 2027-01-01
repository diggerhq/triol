// L02 test harness (from C05's, runtime/start/harness): first EL0 entry. Original code, Apache-2.0. Test harness only.
//
// l02_enter_el0(const u64 frame[34]): install an A07 TrapFrame (x0..x30 at 0..240,
// SP_EL0 at 248, ELR_EL1 at 256, SPSR_EL1 at 264; kernel/traps contract v0) and eret.
// The frame is what B07's from_prepared accepted (kernel/launch); A07's own entry,
// tirol_enter_user, needs its Rust vectors, which this C kernel does not use.
        .text
        .globl  l02_enter_el0
        .p2align 2
l02_enter_el0:
        ldp     x1, x2, [x0, #256]
        msr     ELR_EL1, x1
        msr     SPSR_EL1, x2
        ldr     x1, [x0, #248]
        msr     SP_EL0, x1
        ldp     x2, x3, [x0, #16]
        ldp     x4, x5, [x0, #32]
        ldp     x6, x7, [x0, #48]
        ldp     x8, x9, [x0, #64]
        ldp     x10, x11, [x0, #80]
        ldp     x12, x13, [x0, #96]
        ldp     x14, x15, [x0, #112]
        ldp     x16, x17, [x0, #128]
        ldp     x18, x19, [x0, #144]
        ldp     x20, x21, [x0, #160]
        ldp     x22, x23, [x0, #176]
        ldp     x24, x25, [x0, #192]
        ldp     x26, x27, [x0, #208]
        ldp     x28, x29, [x0, #224]
        ldr     x30, [x0, #240]
        ldp     x0, x1, [x0, #0]
        isb
        eret
