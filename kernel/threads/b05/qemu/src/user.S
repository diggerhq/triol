// F03-2 EL0 program, copied by the guest kernel into the task's one-page image
// (position independent: adr and PC-relative branches only, no literal pool).
// Harness calls are `svc #0` with the number in x16 (harness-only, not Darwin):
//   1 SPAWN(pc, top, arg) -> x0 tid (0 on error), x1 error
//   2 JOIN(tid)           -> x0 exit value, x1 error
//   3 EXIT_THREAD(value)
//   4 REPORT(x0..x3)      kernel prints the four values
//   5 EXIT_PROCESS(code)
// Cases (x2 at entry): 0 second_stack, 1 guard, 2 overlap, 3 stale.
// SCTLR_EL1.SA0 is on: every SP-relative access keeps SP 16-byte aligned.

.section .rodata.f3s_user, "a"
.balign 16
.global f3s_user_start
.global f3s_user_worker
.global f3s_user_end

// Main thread. x0 = challenge VA, x1 = 16, x2 = case, x3 = second stack top,
// sp = the task's own stack top (B05).
f3s_user_start:
    mov     x19, x2
    mov     x23, x3
    movz    x9, #0x4d41                 // main-stack marker 0xf03_0000_4d41
    movk    x9, #0xf03, lsl #32
    str     x9, [sp, #-16]!
    adr     x0, f3s_user_worker
    mov     x1, x23
    mov     x2, x19
    mov     x16, #1                     // SPAWN(worker, top2, case)
    svc     #0
    cbz     x0, 9f
    mov     x20, x0
    cmp     x19, #2                     // overlap: three stacks that overlap live ones
    b.ne    1f
    adr     x0, f3s_user_worker
    mov     x1, x23                     // the live second stack again
    mov     x2, #0
    mov     x16, #1
    svc     #0
    mov     x24, x0
    mov     x25, x1
    adr     x0, f3s_user_worker
    add     x1, x23, #0x8000            // the task's own stack (B05)
    mov     x2, #0
    mov     x16, #1
    svc     #0
    orr     x24, x24, x0
    mov     x26, x1
    adr     x0, f3s_user_worker
    add     x1, x23, #0x4000            // stack page on B05's guard page
    mov     x2, #0
    mov     x16, #1
    svc     #0
    orr     x0, x24, x0                 // every tid 0 when all were refused
    mov     x3, x1
    mov     x1, x25
    mov     x2, x26
    mov     x16, #4                     // REPORT(tids, err, err, err)
    svc     #0
1:  mov     x0, x20
    mov     x16, #2                     // JOIN(worker)
    svc     #0
    ldr     x10, [sp], #16
    cmp     x10, x9
    cset    x2, eq                      // main stack word survived
    mov     x3, #0
    mov     x16, #4                     // REPORT(value, err, main ok, 0)
    svc     #0
    cmp     x19, #3                     // stale: the released stack must fault
    b.ne    2f
    ldur    x0, [x23, #-8]
    mov     x1, #0
    mov     x2, #0
    mov     x3, #0
    mov     x16, #4                     // reached only if the old stack still maps
    svc     #0
2:  mov     x0, #0
    mov     x16, #5
    svc     #0
9:  add     x0, x1, #100                // spawn refused: exit 100 + error
    mov     x16, #5
    svc     #0

// Second thread. x0 = case, sp = its own stack top (F03-2).
f3s_user_worker:
    mov     x9, sp
    mov     x19, x0
    movz    x11, #0x574b                // worker-stack marker 0xf03_0000_574b
    movk    x11, #0xf03, lsl #32
    mov     x10, #0x400                 // 16 KiB / 16: every word of the page
3:  stp     x11, x11, [sp, #-16]!
    subs    x10, x10, #1
    b.ne    3b
    mov     x10, #0x400
    mov     x12, #0
4:  ldp     x13, x14, [sp], #16
    cmp     x13, x11
    cinc    x12, x12, ne
    cmp     x14, x11
    cinc    x12, x12, ne
    subs    x10, x10, #1
    b.ne    4b
    stp     x11, x11, [sp, #-16]!       // leave the marker in the top slot
    add     sp, sp, #16
    cmp     x19, #1                     // guard: store just below the stack page
    b.ne    5f
    sub     x13, sp, #0x4000
    stur    x11, [x13, #-8]
5:  add     x0, x9, x12                 // == top when every word read back
    mov     x16, #3                     // EXIT_THREAD(value)
    svc     #0
    brk     #0
.balign 4
f3s_user_end:
