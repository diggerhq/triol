// F08-4 TSD and counter probe. Original code written for Tirol (F08-4). No SDK, no libc,
// no data, no literal pools, no absolute addresses. A04 v0 conventions: x0 = read-only
// 16-byte challenge, x1 = 16; svc #0x80, x16 selector, x0 result, carry on failure.
//
// Checks, at EL0, what kernel/launch's `launch` promises the initial thread:
//   TPIDRRO_EL0 nonzero and 8-byte aligned, slot 0 == TPIDRRO_EL0 itself,
//   slots 1..511 zero on entry, all 512 words writable and read back,
//   CNTFRQ_EL0 nonzero, CNTVCT_EL0 never goes backwards and does advance.
// Then writes the challenge (T0 DATA n 1 CHALLENGE) and exits 37. Each failed check
// exits with its own status (100-110). With the counter trap left on, the first
// mrs of CNTFRQ_EL0 traps to EL1 instead (the kernel reports a T0 FAULT).

    .text
    .globl _start
_start:
    mov     x19, x0                 // challenge pointer
    cmp     x1, #16
    b.ne    bad_len

    mrs     x9, tpidrro_el0
    cbz     x9, bad_tsd_zero
    tst     x9, #7
    b.ne    bad_tsd_align
    ldr     x10, [x9]
    cmp     x10, x9
    b.ne    bad_tsd_self

    // slots 1..511: zero on entry, then write x9 ^ i
    mov     x11, #1
1:  ldr     x10, [x9, x11, lsl #3]
    cbnz    x10, bad_tsd_dirty
    eor     x10, x9, x11
    str     x10, [x9, x11, lsl #3]
    add     x11, x11, #1
    cmp     x11, #512
    b.lo    1b
    // slot 0 writable too (same value), then read every word back
    str     x9, [x9]
    mov     x11, #0
2:  ldr     x10, [x9, x11, lsl #3]
    eor     x12, x9, x11
    cmp     x10, x12
    b.ne    bad_tsd_readback
    add     x11, x11, #1
    cmp     x11, #512
    b.lo    2b

    // counter: frequency, then monotonic and advancing
    mrs     x11, cntfrq_el0
    cbz     x11, bad_freq
    isb
    mrs     x12, cntvct_el0
    mov     x14, #0x100000          // bounded wait for one tick
3:  isb
    mrs     x13, cntvct_el0
    cmp     x13, x12
    b.lo    bad_backwards
    b.hi    4f
    subs    x14, x14, #1
    b.ne    3b
    b       bad_stuck
4:  mov     x14, #1000              // then 1000 more reads, none going back
5:  mov     x12, x13
    isb
    mrs     x13, cntvct_el0
    cmp     x13, x12
    b.lo    bad_backwards
    subs    x14, x14, #1
    b.ne    5b

    // write(1, challenge, 16)
    mov     x0, #1
    mov     x1, x19
    mov     x2, #16
    cmp     xzr, xzr                // C=1, must be cleared by the kernel
    mov     x16, #4
    svc     #0x80
    b.cs    bad_write
    cmp     x0, #16
    b.ne    bad_write
    mov     x0, #37
    b       do_exit

bad_len:          mov x0, #100
                  b   do_exit
bad_tsd_zero:     mov x0, #101
                  b   do_exit
bad_tsd_align:    mov x0, #102
                  b   do_exit
bad_tsd_self:     mov x0, #103
                  b   do_exit
bad_tsd_dirty:    mov x0, #104
                  b   do_exit
bad_tsd_readback: mov x0, #105
                  b   do_exit
bad_freq:         mov x0, #106
                  b   do_exit
bad_backwards:    mov x0, #107
                  b   do_exit
bad_stuck:        mov x0, #108
                  b   do_exit
bad_write:        mov x0, #109
do_exit:
    mov     x16, #1
    svc     #0x80
    udf     #0
