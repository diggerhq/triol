// Tirol A07: AArch64 exception vectors, trap entry/return and EL0 entry.
// Original code. Architecture facts from Arm DDI 0487 (vector layout D1.3,
// ESR/ELR/SPSR/FAR semantics, ERET). Offsets come from Rust as operands and
// are checked against literals here; Rust checks them with offset_of!.

.set TT_CTX,      {ctx_size}
.set TT_FRAME,    {frame_size}
.set TT_X30,      {off_x30}
.set TT_SP_EL0,   {off_sp_el0}
.set TT_ELR,      {off_elr}
.set TT_SPSR,     {off_spsr}
.set TT_ESR,      {ctx_info} + {info_esr}
.set TT_FAR,      {ctx_info} + {info_far}
.set TT_VEC,      {ctx_info} + {info_vector}
.set TT_SP1,      {ctx_info} + {info_sp_el1}
.set TT_PANIC,    {tag_panic}
.set TT_BREAK,    {break_restore}

.if TT_CTX != 304 || TT_FRAME != 272 || TT_X30 != 240 || TT_SP_EL0 != 248
.error "A07 trap frame layout drifted from contract v0"
.endif
.if TT_ELR != 256 || TT_SPSR != 264 || TT_ESR != 272 || TT_FAR != 280
.error "A07 trap frame layout drifted from contract v0"
.endif
.if TT_VEC != 288 || TT_SP1 != 296 || (TT_CTX % 16) != 0
.error "A07 trap context layout drifted"
.endif
.if TT_ESR + 8 != TT_FAR || TT_X30 + 8 != TT_SP_EL0 || TT_ELR + 8 != TT_SPSR
.error "A07 paired stores need adjacent fields"
.endif

// Callee-saved area of tirol_enter_user: x19..x30, then the caller's frame.
.set TE_FRAMEPTR, 96
.set TE_SIZE,     112

// Offset symbols for inspection with llvm-nm (absolute, no code uses them).
.globl tirol_trap_off_ctx_size
.globl tirol_trap_off_sp_el0
.globl tirol_trap_off_elr_el1
.globl tirol_trap_off_spsr_el1
.globl tirol_trap_off_esr_el1
.globl tirol_trap_off_far_el1
.globl tirol_trap_off_vector
.set tirol_trap_off_ctx_size, TT_CTX
.set tirol_trap_off_sp_el0, TT_SP_EL0
.set tirol_trap_off_elr_el1, TT_ELR
.set tirol_trap_off_spsr_el1, TT_SPSR
.set tirol_trap_off_esr_el1, TT_ESR
.set tirol_trap_off_far_el1, TT_FAR
.set tirol_trap_off_vector, TT_VEC

.section .text.tirol_traps, "ax"

.macro TT_SLOT index
// .org fails to assemble if the previous slot overflowed its 0x80 bytes.
.org tirol_trap_vectors + \index * 0x80
    sub     sp, sp, #TT_CTX
    stp     x0, x1, [sp, #0]
    mov     x0, #\index
    b       tirol_trap_entry
.endm

.balign 2048
.globl tirol_trap_vectors
tirol_trap_vectors:
    TT_SLOT 0
    TT_SLOT 1
    TT_SLOT 2
    TT_SLOT 3
    TT_SLOT 4
    TT_SLOT 5
    TT_SLOT 6
    TT_SLOT 7
    TT_SLOT 8
    TT_SLOT 9
    TT_SLOT 10
    TT_SLOT 11
    TT_SLOT 12
    TT_SLOT 13
    TT_SLOT 14
    TT_SLOT 15
.org tirol_trap_vectors + 2048

// x0 = vector slot; x0 and x1 of the interrupted context are saved.
tirol_trap_entry:
    str     x0, [sp, #TT_VEC]
    stp     x2, x3, [sp, #16]
    stp     x4, x5, [sp, #32]
    stp     x6, x7, [sp, #48]
    stp     x8, x9, [sp, #64]
    stp     x10, x11, [sp, #80]
    stp     x12, x13, [sp, #96]
    stp     x14, x15, [sp, #112]
    stp     x16, x17, [sp, #128]
    stp     x18, x19, [sp, #144]
    stp     x20, x21, [sp, #160]
    stp     x22, x23, [sp, #176]
    stp     x24, x25, [sp, #192]
    stp     x26, x27, [sp, #208]
    stp     x28, x29, [sp, #224]
    mrs     x0, sp_el0
    stp     x30, x0, [sp, #TT_X30]
    mrs     x0, elr_el1
    mrs     x1, spsr_el1
    stp     x0, x1, [sp, #TT_ELR]
    mrs     x0, esr_el1
    mrs     x1, far_el1
    stp     x0, x1, [sp, #TT_ESR]
    add     x0, sp, #TT_CTX
    str     x0, [sp, #TT_SP1]
    mov     x0, sp
    tst     x0, #15
    b.ne    tirol_trap_halt
    bl      tirol_trap_dispatch
    and     x1, x0, #0xff
    cbz     x1, tirol_trap_restore
    cmp     x1, #TT_PANIC
    b.eq    tirol_trap_halt
    // A terminal user outcome is only legal for a lower-EL AArch64 sync
    // trap (slot 8) or IRQ (slot 9).
    ldr     x2, [sp, #TT_VEC]
    sub     x2, x2, #8
    cmp     x2, #1
    b.hi    tirol_trap_halt
    b       tirol_trap_leave

tirol_trap_restore:
    ldp     x0, x1, [sp, #TT_ELR]
    msr     elr_el1, x0
    msr     spsr_el1, x1
    ldr     x0, [sp, #TT_SP_EL0]
    msr     sp_el0, x0
    ldp     x2, x3, [sp, #16]
    ldp     x4, x5, [sp, #32]
    ldp     x6, x7, [sp, #48]
    ldp     x8, x9, [sp, #64]
    ldp     x10, x11, [sp, #80]
    ldp     x12, x13, [sp, #96]
    ldp     x14, x15, [sp, #112]
    ldp     x16, x17, [sp, #128]
    ldp     x18, x19, [sp, #144]
    ldp     x20, x21, [sp, #160]
    ldp     x22, x23, [sp, #176]
    ldp     x24, x25, [sp, #192]
    ldp     x26, x27, [sp, #208]
    ldp     x28, x29, [sp, #224]
    ldr     x30, [sp, #TT_X30]
    ldp     x0, x1, [sp, #0]
.if TT_BREAK
    // Negative control build only: lose x7 on every return.
    mov     x7, xzr
.endif
    add     sp, sp, #TT_CTX
    eret
    dsb     nsh
    isb

// Terminal user outcome in x0: copy the final frame to the caller's frame,
// drop the trap context and return from tirol_enter_user with x0.
tirol_trap_leave:
    add     x9, sp, #TT_CTX
    ldr     x10, [x9, #TE_FRAMEPTR]
    mov     x11, sp
    mov     x12, #(TT_FRAME / 16)
1:
    ldp     x13, x14, [x11], #16
    stp     x13, x14, [x10], #16
    subs    x12, x12, #1
    b.ne    1b
    mov     sp, x9
    ldp     x19, x20, [sp, #0]
    ldp     x21, x22, [sp, #16]
    ldp     x23, x24, [sp, #32]
    ldp     x25, x26, [sp, #48]
    ldp     x27, x28, [sp, #64]
    ldp     x29, x30, [sp, #80]
    add     sp, sp, #TE_SIZE
    ret

.globl tirol_trap_halt
tirol_trap_halt:
    msr     daifset, #0xf
1:
    wfe
    b       1b

// u64 tirol_enter_user(TrapFrame *frame)
// Runs the frame at EL0 until a trap ends the run; returns the encoded outcome.
// The caller (Rust run_user) has checked EL1, SPSel=1, VBAR and the SPSR.
.globl tirol_enter_user
tirol_enter_user:
    sub     sp, sp, #TE_SIZE
    stp     x19, x20, [sp, #0]
    stp     x21, x22, [sp, #16]
    stp     x23, x24, [sp, #32]
    stp     x25, x26, [sp, #48]
    stp     x27, x28, [sp, #64]
    stp     x29, x30, [sp, #80]
    str     x0, [sp, #TE_FRAMEPTR]
    mov     x1, sp
    tst     x1, #15
    b.ne    tirol_trap_halt
    ldp     x1, x2, [x0, #TT_ELR]
    msr     elr_el1, x1
    msr     spsr_el1, x2
    ldr     x1, [x0, #TT_SP_EL0]
    msr     sp_el0, x1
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
    ldr     x30, [x0, #TT_X30]
    ldp     x0, x1, [x0, #0]
    eret
    dsb     nsh
    isb

// Raw EL0 probe, assembled from mnemonics. Must match probe::PROBE_WORDS.
.section .text.tirol_el0_probe, "ax"
.balign 16
.globl tirol_el0_probe
tirol_el0_probe:
    svc     #0x10
    svc     #0x11
    b.cc    2f
    svc     #0x12
    udf     #7
    b       .
2:
    svc     #0x1f
    b       .
    mov     x16, #1
    mov     x0, #37
    svc     #0x80
    b       .
    brk     #0x42
    b       .
    ldr     x1, [x0]
    svc     #0x13
tirol_el0_probe_end:
// Size check that also assembles with optimisation (a label difference is not
// an absolute expression for `.if` there): `.org` fails if the probe grew past
// 64 bytes; a shorter probe fails check.sh's word-for-word comparison.
.org tirol_el0_probe + 64
