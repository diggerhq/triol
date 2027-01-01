// EL0 register-preservation worker for the F03 QEMU harness. Original code.
// x0 = seed, x1 = expected TPIDRRO_EL0 (the TLS base the spawner asked for).
// Fills x2..x30 (less scratch x16, x17 and loop counter x20), V0..V31, TPIDR_EL0,
// FPCR and FPSR with seed-derived values and mirrors them in a block on its own
// stack. Every iteration it compares each register with the block, then bumps
// both, so a restore of a stale or foreign snapshot is caught. Exits with 0,
// or 100+n (Xn), 200+n (Vn), 301 TPIDR_EL0, 302 TPIDRRO_EL0, 303 FPCR, 304 FPSR,
// 305 SP.
.arch_extension fp
.arch_extension simd
.set W_V, 256
.set W_TPIDR, 768
.set W_TPIDRRO, 776
.set W_FPCR, 784
.set W_FPSR, 792
.set W_SP, 800
.set SYS_EXIT, 6
.section .text.f03_worker, "ax"
.balign 16
.globl f03_worker
f03_worker:
    sub     sp, sp, #1024
    mrs     x16, tpidrro_el0
    cmp     x16, x1
    mov     x16, #302
    b.ne    8f
    str     x1, [sp, #W_TPIDRRO]
    mov     x16, sp
    str     x16, [sp, #W_SP]
    eor     x16, x0, #0xff00
    msr     tpidr_el0, x16
    str     x16, [sp, #W_TPIDR]
    and     x16, x0, #3
    lsl     x16, x16, #22
    msr     fpcr, x16
    mrs     x16, fpcr
    str     x16, [sp, #W_FPCR]
    and     x16, x0, #1
    lsl     x16, x16, #27
    orr     x16, x16, #0x10
    msr     fpsr, x16
    mrs     x16, fpsr
    str     x16, [sp, #W_FPSR]
    add     x16, x0, #256
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 0)]
    str     x17, [sp, #(W_V + 0 + 8)]
    mov     v0.d[0], x16
    mov     v0.d[1], x17
    add     x16, x0, #257
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 16)]
    str     x17, [sp, #(W_V + 16 + 8)]
    mov     v1.d[0], x16
    mov     v1.d[1], x17
    add     x16, x0, #258
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 32)]
    str     x17, [sp, #(W_V + 32 + 8)]
    mov     v2.d[0], x16
    mov     v2.d[1], x17
    add     x16, x0, #259
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 48)]
    str     x17, [sp, #(W_V + 48 + 8)]
    mov     v3.d[0], x16
    mov     v3.d[1], x17
    add     x16, x0, #260
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 64)]
    str     x17, [sp, #(W_V + 64 + 8)]
    mov     v4.d[0], x16
    mov     v4.d[1], x17
    add     x16, x0, #261
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 80)]
    str     x17, [sp, #(W_V + 80 + 8)]
    mov     v5.d[0], x16
    mov     v5.d[1], x17
    add     x16, x0, #262
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 96)]
    str     x17, [sp, #(W_V + 96 + 8)]
    mov     v6.d[0], x16
    mov     v6.d[1], x17
    add     x16, x0, #263
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 112)]
    str     x17, [sp, #(W_V + 112 + 8)]
    mov     v7.d[0], x16
    mov     v7.d[1], x17
    add     x16, x0, #264
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 128)]
    str     x17, [sp, #(W_V + 128 + 8)]
    mov     v8.d[0], x16
    mov     v8.d[1], x17
    add     x16, x0, #265
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 144)]
    str     x17, [sp, #(W_V + 144 + 8)]
    mov     v9.d[0], x16
    mov     v9.d[1], x17
    add     x16, x0, #266
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 160)]
    str     x17, [sp, #(W_V + 160 + 8)]
    mov     v10.d[0], x16
    mov     v10.d[1], x17
    add     x16, x0, #267
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 176)]
    str     x17, [sp, #(W_V + 176 + 8)]
    mov     v11.d[0], x16
    mov     v11.d[1], x17
    add     x16, x0, #268
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 192)]
    str     x17, [sp, #(W_V + 192 + 8)]
    mov     v12.d[0], x16
    mov     v12.d[1], x17
    add     x16, x0, #269
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 208)]
    str     x17, [sp, #(W_V + 208 + 8)]
    mov     v13.d[0], x16
    mov     v13.d[1], x17
    add     x16, x0, #270
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 224)]
    str     x17, [sp, #(W_V + 224 + 8)]
    mov     v14.d[0], x16
    mov     v14.d[1], x17
    add     x16, x0, #271
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 240)]
    str     x17, [sp, #(W_V + 240 + 8)]
    mov     v15.d[0], x16
    mov     v15.d[1], x17
    add     x16, x0, #272
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 256)]
    str     x17, [sp, #(W_V + 256 + 8)]
    mov     v16.d[0], x16
    mov     v16.d[1], x17
    add     x16, x0, #273
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 272)]
    str     x17, [sp, #(W_V + 272 + 8)]
    mov     v17.d[0], x16
    mov     v17.d[1], x17
    add     x16, x0, #274
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 288)]
    str     x17, [sp, #(W_V + 288 + 8)]
    mov     v18.d[0], x16
    mov     v18.d[1], x17
    add     x16, x0, #275
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 304)]
    str     x17, [sp, #(W_V + 304 + 8)]
    mov     v19.d[0], x16
    mov     v19.d[1], x17
    add     x16, x0, #276
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 320)]
    str     x17, [sp, #(W_V + 320 + 8)]
    mov     v20.d[0], x16
    mov     v20.d[1], x17
    add     x16, x0, #277
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 336)]
    str     x17, [sp, #(W_V + 336 + 8)]
    mov     v21.d[0], x16
    mov     v21.d[1], x17
    add     x16, x0, #278
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 352)]
    str     x17, [sp, #(W_V + 352 + 8)]
    mov     v22.d[0], x16
    mov     v22.d[1], x17
    add     x16, x0, #279
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 368)]
    str     x17, [sp, #(W_V + 368 + 8)]
    mov     v23.d[0], x16
    mov     v23.d[1], x17
    add     x16, x0, #280
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 384)]
    str     x17, [sp, #(W_V + 384 + 8)]
    mov     v24.d[0], x16
    mov     v24.d[1], x17
    add     x16, x0, #281
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 400)]
    str     x17, [sp, #(W_V + 400 + 8)]
    mov     v25.d[0], x16
    mov     v25.d[1], x17
    add     x16, x0, #282
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 416)]
    str     x17, [sp, #(W_V + 416 + 8)]
    mov     v26.d[0], x16
    mov     v26.d[1], x17
    add     x16, x0, #283
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 432)]
    str     x17, [sp, #(W_V + 432 + 8)]
    mov     v27.d[0], x16
    mov     v27.d[1], x17
    add     x16, x0, #284
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 448)]
    str     x17, [sp, #(W_V + 448 + 8)]
    mov     v28.d[0], x16
    mov     v28.d[1], x17
    add     x16, x0, #285
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 464)]
    str     x17, [sp, #(W_V + 464 + 8)]
    mov     v29.d[0], x16
    mov     v29.d[1], x17
    add     x16, x0, #286
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 480)]
    str     x17, [sp, #(W_V + 480 + 8)]
    mov     v30.d[0], x16
    mov     v30.d[1], x17
    add     x16, x0, #287
    add     x17, x16, x0, lsl #32
    str     x16, [sp, #(W_V + 496)]
    str     x17, [sp, #(W_V + 496 + 8)]
    mov     v31.d[0], x16
    mov     v31.d[1], x17
    add     x2, x0, #2
    str     x2, [sp, #16]
    add     x3, x0, #3
    str     x3, [sp, #24]
    add     x4, x0, #4
    str     x4, [sp, #32]
    add     x5, x0, #5
    str     x5, [sp, #40]
    add     x6, x0, #6
    str     x6, [sp, #48]
    add     x7, x0, #7
    str     x7, [sp, #56]
    add     x8, x0, #8
    str     x8, [sp, #64]
    add     x9, x0, #9
    str     x9, [sp, #72]
    add     x10, x0, #10
    str     x10, [sp, #80]
    add     x11, x0, #11
    str     x11, [sp, #88]
    add     x12, x0, #12
    str     x12, [sp, #96]
    add     x13, x0, #13
    str     x13, [sp, #104]
    add     x14, x0, #14
    str     x14, [sp, #112]
    add     x15, x0, #15
    str     x15, [sp, #120]
    add     x18, x0, #18
    str     x18, [sp, #144]
    add     x19, x0, #19
    str     x19, [sp, #152]
    add     x21, x0, #21
    str     x21, [sp, #168]
    add     x22, x0, #22
    str     x22, [sp, #176]
    add     x23, x0, #23
    str     x23, [sp, #184]
    add     x24, x0, #24
    str     x24, [sp, #192]
    add     x25, x0, #25
    str     x25, [sp, #200]
    add     x26, x0, #26
    str     x26, [sp, #208]
    add     x27, x0, #27
    str     x27, [sp, #216]
    add     x28, x0, #28
    str     x28, [sp, #224]
    add     x29, x0, #29
    str     x29, [sp, #232]
    add     x30, x0, #30
    str     x30, [sp, #240]
    .globl f03_worker_loop
f03_worker_loop:
    movz    x20, #ITERATIONS
1:
    ldr     x0, [sp, #16]
    cmp     x0, x2
    mov     x16, #102
    b.ne    8f
    add     x2, x2, #1
    add     x0, x0, #1
    str     x0, [sp, #16]
    ldr     x0, [sp, #24]
    cmp     x0, x3
    mov     x16, #103
    b.ne    8f
    add     x3, x3, #1
    add     x0, x0, #1
    str     x0, [sp, #24]
    ldr     x0, [sp, #32]
    cmp     x0, x4
    mov     x16, #104
    b.ne    8f
    add     x4, x4, #1
    add     x0, x0, #1
    str     x0, [sp, #32]
    ldr     x0, [sp, #40]
    cmp     x0, x5
    mov     x16, #105
    b.ne    8f
    add     x5, x5, #1
    add     x0, x0, #1
    str     x0, [sp, #40]
    ldr     x0, [sp, #48]
    cmp     x0, x6
    mov     x16, #106
    b.ne    8f
    add     x6, x6, #1
    add     x0, x0, #1
    str     x0, [sp, #48]
    ldr     x0, [sp, #56]
    cmp     x0, x7
    mov     x16, #107
    b.ne    8f
    add     x7, x7, #1
    add     x0, x0, #1
    str     x0, [sp, #56]
    ldr     x0, [sp, #64]
    cmp     x0, x8
    mov     x16, #108
    b.ne    8f
    add     x8, x8, #1
    add     x0, x0, #1
    str     x0, [sp, #64]
    ldr     x0, [sp, #72]
    cmp     x0, x9
    mov     x16, #109
    b.ne    8f
    add     x9, x9, #1
    add     x0, x0, #1
    str     x0, [sp, #72]
    ldr     x0, [sp, #80]
    cmp     x0, x10
    mov     x16, #110
    b.ne    8f
    add     x10, x10, #1
    add     x0, x0, #1
    str     x0, [sp, #80]
    ldr     x0, [sp, #88]
    cmp     x0, x11
    mov     x16, #111
    b.ne    8f
    add     x11, x11, #1
    add     x0, x0, #1
    str     x0, [sp, #88]
    ldr     x0, [sp, #96]
    cmp     x0, x12
    mov     x16, #112
    b.ne    8f
    add     x12, x12, #1
    add     x0, x0, #1
    str     x0, [sp, #96]
    ldr     x0, [sp, #104]
    cmp     x0, x13
    mov     x16, #113
    b.ne    8f
    add     x13, x13, #1
    add     x0, x0, #1
    str     x0, [sp, #104]
    ldr     x0, [sp, #112]
    cmp     x0, x14
    mov     x16, #114
    b.ne    8f
    add     x14, x14, #1
    add     x0, x0, #1
    str     x0, [sp, #112]
    ldr     x0, [sp, #120]
    cmp     x0, x15
    mov     x16, #115
    b.ne    8f
    add     x15, x15, #1
    add     x0, x0, #1
    str     x0, [sp, #120]
    ldr     x0, [sp, #144]
    cmp     x0, x18
    mov     x16, #118
    b.ne    8f
    add     x18, x18, #1
    add     x0, x0, #1
    str     x0, [sp, #144]
    ldr     x0, [sp, #152]
    cmp     x0, x19
    mov     x16, #119
    b.ne    8f
    add     x19, x19, #1
    add     x0, x0, #1
    str     x0, [sp, #152]
    ldr     x0, [sp, #168]
    cmp     x0, x21
    mov     x16, #121
    b.ne    8f
    add     x21, x21, #1
    add     x0, x0, #1
    str     x0, [sp, #168]
    ldr     x0, [sp, #176]
    cmp     x0, x22
    mov     x16, #122
    b.ne    8f
    add     x22, x22, #1
    add     x0, x0, #1
    str     x0, [sp, #176]
    ldr     x0, [sp, #184]
    cmp     x0, x23
    mov     x16, #123
    b.ne    8f
    add     x23, x23, #1
    add     x0, x0, #1
    str     x0, [sp, #184]
    ldr     x0, [sp, #192]
    cmp     x0, x24
    mov     x16, #124
    b.ne    8f
    add     x24, x24, #1
    add     x0, x0, #1
    str     x0, [sp, #192]
    ldr     x0, [sp, #200]
    cmp     x0, x25
    mov     x16, #125
    b.ne    8f
    add     x25, x25, #1
    add     x0, x0, #1
    str     x0, [sp, #200]
    ldr     x0, [sp, #208]
    cmp     x0, x26
    mov     x16, #126
    b.ne    8f
    add     x26, x26, #1
    add     x0, x0, #1
    str     x0, [sp, #208]
    ldr     x0, [sp, #216]
    cmp     x0, x27
    mov     x16, #127
    b.ne    8f
    add     x27, x27, #1
    add     x0, x0, #1
    str     x0, [sp, #216]
    ldr     x0, [sp, #224]
    cmp     x0, x28
    mov     x16, #128
    b.ne    8f
    add     x28, x28, #1
    add     x0, x0, #1
    str     x0, [sp, #224]
    ldr     x0, [sp, #232]
    cmp     x0, x29
    mov     x16, #129
    b.ne    8f
    add     x29, x29, #1
    add     x0, x0, #1
    str     x0, [sp, #232]
    ldr     x0, [sp, #240]
    cmp     x0, x30
    mov     x16, #130
    b.ne    8f
    add     x30, x30, #1
    add     x0, x0, #1
    str     x0, [sp, #240]
    ldr     x0, [sp, #256]
    ldr     x1, [sp, #264]
    mov     x16, v0.d[0]
    mov     x17, v0.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #200
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #256]
    str     x1, [sp, #264]
    mov     v0.d[0], x0
    mov     v0.d[1], x1
    ldr     x0, [sp, #272]
    ldr     x1, [sp, #280]
    mov     x16, v1.d[0]
    mov     x17, v1.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #201
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #272]
    str     x1, [sp, #280]
    mov     v1.d[0], x0
    mov     v1.d[1], x1
    ldr     x0, [sp, #288]
    ldr     x1, [sp, #296]
    mov     x16, v2.d[0]
    mov     x17, v2.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #202
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #288]
    str     x1, [sp, #296]
    mov     v2.d[0], x0
    mov     v2.d[1], x1
    ldr     x0, [sp, #304]
    ldr     x1, [sp, #312]
    mov     x16, v3.d[0]
    mov     x17, v3.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #203
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #304]
    str     x1, [sp, #312]
    mov     v3.d[0], x0
    mov     v3.d[1], x1
    ldr     x0, [sp, #320]
    ldr     x1, [sp, #328]
    mov     x16, v4.d[0]
    mov     x17, v4.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #204
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #320]
    str     x1, [sp, #328]
    mov     v4.d[0], x0
    mov     v4.d[1], x1
    ldr     x0, [sp, #336]
    ldr     x1, [sp, #344]
    mov     x16, v5.d[0]
    mov     x17, v5.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #205
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #336]
    str     x1, [sp, #344]
    mov     v5.d[0], x0
    mov     v5.d[1], x1
    ldr     x0, [sp, #352]
    ldr     x1, [sp, #360]
    mov     x16, v6.d[0]
    mov     x17, v6.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #206
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #352]
    str     x1, [sp, #360]
    mov     v6.d[0], x0
    mov     v6.d[1], x1
    ldr     x0, [sp, #368]
    ldr     x1, [sp, #376]
    mov     x16, v7.d[0]
    mov     x17, v7.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #207
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #368]
    str     x1, [sp, #376]
    mov     v7.d[0], x0
    mov     v7.d[1], x1
    ldr     x0, [sp, #384]
    ldr     x1, [sp, #392]
    mov     x16, v8.d[0]
    mov     x17, v8.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #208
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #384]
    str     x1, [sp, #392]
    mov     v8.d[0], x0
    mov     v8.d[1], x1
    ldr     x0, [sp, #400]
    ldr     x1, [sp, #408]
    mov     x16, v9.d[0]
    mov     x17, v9.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #209
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #400]
    str     x1, [sp, #408]
    mov     v9.d[0], x0
    mov     v9.d[1], x1
    ldr     x0, [sp, #416]
    ldr     x1, [sp, #424]
    mov     x16, v10.d[0]
    mov     x17, v10.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #210
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #416]
    str     x1, [sp, #424]
    mov     v10.d[0], x0
    mov     v10.d[1], x1
    ldr     x0, [sp, #432]
    ldr     x1, [sp, #440]
    mov     x16, v11.d[0]
    mov     x17, v11.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #211
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #432]
    str     x1, [sp, #440]
    mov     v11.d[0], x0
    mov     v11.d[1], x1
    ldr     x0, [sp, #448]
    ldr     x1, [sp, #456]
    mov     x16, v12.d[0]
    mov     x17, v12.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #212
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #448]
    str     x1, [sp, #456]
    mov     v12.d[0], x0
    mov     v12.d[1], x1
    ldr     x0, [sp, #464]
    ldr     x1, [sp, #472]
    mov     x16, v13.d[0]
    mov     x17, v13.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #213
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #464]
    str     x1, [sp, #472]
    mov     v13.d[0], x0
    mov     v13.d[1], x1
    ldr     x0, [sp, #480]
    ldr     x1, [sp, #488]
    mov     x16, v14.d[0]
    mov     x17, v14.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #214
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #480]
    str     x1, [sp, #488]
    mov     v14.d[0], x0
    mov     v14.d[1], x1
    ldr     x0, [sp, #496]
    ldr     x1, [sp, #504]
    mov     x16, v15.d[0]
    mov     x17, v15.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #215
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #496]
    str     x1, [sp, #504]
    mov     v15.d[0], x0
    mov     v15.d[1], x1
    ldr     x0, [sp, #512]
    ldr     x1, [sp, #520]
    mov     x16, v16.d[0]
    mov     x17, v16.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #216
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #512]
    str     x1, [sp, #520]
    mov     v16.d[0], x0
    mov     v16.d[1], x1
    ldr     x0, [sp, #528]
    ldr     x1, [sp, #536]
    mov     x16, v17.d[0]
    mov     x17, v17.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #217
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #528]
    str     x1, [sp, #536]
    mov     v17.d[0], x0
    mov     v17.d[1], x1
    ldr     x0, [sp, #544]
    ldr     x1, [sp, #552]
    mov     x16, v18.d[0]
    mov     x17, v18.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #218
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #544]
    str     x1, [sp, #552]
    mov     v18.d[0], x0
    mov     v18.d[1], x1
    ldr     x0, [sp, #560]
    ldr     x1, [sp, #568]
    mov     x16, v19.d[0]
    mov     x17, v19.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #219
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #560]
    str     x1, [sp, #568]
    mov     v19.d[0], x0
    mov     v19.d[1], x1
    ldr     x0, [sp, #576]
    ldr     x1, [sp, #584]
    mov     x16, v20.d[0]
    mov     x17, v20.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #220
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #576]
    str     x1, [sp, #584]
    mov     v20.d[0], x0
    mov     v20.d[1], x1
    ldr     x0, [sp, #592]
    ldr     x1, [sp, #600]
    mov     x16, v21.d[0]
    mov     x17, v21.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #221
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #592]
    str     x1, [sp, #600]
    mov     v21.d[0], x0
    mov     v21.d[1], x1
    ldr     x0, [sp, #608]
    ldr     x1, [sp, #616]
    mov     x16, v22.d[0]
    mov     x17, v22.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #222
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #608]
    str     x1, [sp, #616]
    mov     v22.d[0], x0
    mov     v22.d[1], x1
    ldr     x0, [sp, #624]
    ldr     x1, [sp, #632]
    mov     x16, v23.d[0]
    mov     x17, v23.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #223
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #624]
    str     x1, [sp, #632]
    mov     v23.d[0], x0
    mov     v23.d[1], x1
    ldr     x0, [sp, #640]
    ldr     x1, [sp, #648]
    mov     x16, v24.d[0]
    mov     x17, v24.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #224
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #640]
    str     x1, [sp, #648]
    mov     v24.d[0], x0
    mov     v24.d[1], x1
    ldr     x0, [sp, #656]
    ldr     x1, [sp, #664]
    mov     x16, v25.d[0]
    mov     x17, v25.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #225
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #656]
    str     x1, [sp, #664]
    mov     v25.d[0], x0
    mov     v25.d[1], x1
    ldr     x0, [sp, #672]
    ldr     x1, [sp, #680]
    mov     x16, v26.d[0]
    mov     x17, v26.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #226
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #672]
    str     x1, [sp, #680]
    mov     v26.d[0], x0
    mov     v26.d[1], x1
    ldr     x0, [sp, #688]
    ldr     x1, [sp, #696]
    mov     x16, v27.d[0]
    mov     x17, v27.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #227
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #688]
    str     x1, [sp, #696]
    mov     v27.d[0], x0
    mov     v27.d[1], x1
    ldr     x0, [sp, #704]
    ldr     x1, [sp, #712]
    mov     x16, v28.d[0]
    mov     x17, v28.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #228
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #704]
    str     x1, [sp, #712]
    mov     v28.d[0], x0
    mov     v28.d[1], x1
    ldr     x0, [sp, #720]
    ldr     x1, [sp, #728]
    mov     x16, v29.d[0]
    mov     x17, v29.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #229
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #720]
    str     x1, [sp, #728]
    mov     v29.d[0], x0
    mov     v29.d[1], x1
    ldr     x0, [sp, #736]
    ldr     x1, [sp, #744]
    mov     x16, v30.d[0]
    mov     x17, v30.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #230
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #736]
    str     x1, [sp, #744]
    mov     v30.d[0], x0
    mov     v30.d[1], x1
    ldr     x0, [sp, #752]
    ldr     x1, [sp, #760]
    mov     x16, v31.d[0]
    mov     x17, v31.d[1]
    cmp     x16, x0
    ccmp    x17, x1, #0, eq
    mov     x16, #231
    b.ne    8f
    add     x0, x0, #1
    add     x1, x1, #3
    str     x0, [sp, #752]
    str     x1, [sp, #760]
    mov     v31.d[0], x0
    mov     v31.d[1], x1
    mrs     x0, tpidr_el0
    ldr     x1, [sp, #W_TPIDR]
    cmp     x0, x1
    mov     x16, #301
    b.ne    8f
    add     x0, x0, #1
    msr     tpidr_el0, x0
    str     x0, [sp, #W_TPIDR]
    mrs     x0, tpidrro_el0
    ldr     x1, [sp, #W_TPIDRRO]
    cmp     x0, x1
    mov     x16, #302
    b.ne    8f
    mrs     x0, fpcr
    ldr     x1, [sp, #W_FPCR]
    cmp     x0, x1
    mov     x16, #303
    b.ne    8f
    mrs     x0, fpsr
    ldr     x1, [sp, #W_FPSR]
    cmp     x0, x1
    mov     x16, #304
    b.ne    8f
    mov     x0, sp
    ldr     x1, [sp, #W_SP]
    cmp     x0, x1
    mov     x16, #305
    b.ne    8f
    subs    x20, x20, #1
    b.ne    1b
    .globl f03_worker_loop_end
f03_worker_loop_end:
    mov     x0, #0
    b       9f
8:  mov     x0, x16
9:  mov     x1, #0
    mov     x16, #SYS_EXIT
    svc     #0
    b       .
