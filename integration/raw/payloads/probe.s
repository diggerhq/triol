// B06 probe payload: unmapped-buffer and unknown-call cases, and a visible PID.
// Original code written for Tirol (B06). No SDK, no libc, no data, no literal pools,
// no absolute addresses. Same v0 conventions as fixtures/static (A04): x0 = read-only
// 16-byte challenge, x1 = 16; svc #0x80, x16 selector, x0 result, carry + positive
// errno on failure. Carry is forced to the wrong value before every call.
//
// Serial under a correct kernel (launch n, pid p):
//   T0 DATA n 1 <p as 4 little-endian bytes>
//   T0 UNSUPPORTED n bsd_999
//   T0 EXIT n 37
// Each failed check exits with its own status (100-116); 37 means all passed.

    .text
    .globl _start
_start:
    mov     x19, x0                 // challenge pointer
    cmp     x1, #16
    b.ne    bad_len

    // getpid: positive
    cmp     xzr, xzr                // C=1
    mov     x16, #20
    svc     #0x80
    b.cs    bad_pid_err
    cmp     x0, #0
    b.le    bad_pid_val
    mov     x21, x0

    // write(1, &pid, 4) from the stack: makes the PID visible as a DATA record
    sub     sp, sp, #16
    str     w21, [sp]
    mov     x0, #1
    mov     x1, sp
    mov     x2, #4
    cmp     xzr, xzr                // C=1
    mov     x16, #4
    svc     #0x80
    b.cs    bad_pidw_err
    cmp     x0, #4
    b.ne    bad_pidw_len
    add     sp, sp, #16

    // write(1, 0x10, 16): null page, never mapped -> EFAULT (14), nothing written
    mov     x0, #1
    mov     x1, #0x10
    mov     x2, #16
    cmn     xzr, xzr                // C=0
    mov     x16, #4
    svc     #0x80
    b.cc    bad_null_ok
    cmp     x0, #14
    b.ne    bad_null_errno

    // write(1, guard, 16): first byte of the guard page below the stack page
    mov     x9, sp
    mov     x11, #0x3fff
    add     x9, x9, x11
    and     x9, x9, #0xffffffffffffc000   // align_up(sp, 16 KiB)
    sub     x1, x9, #0x8000         // minus two pages
    mov     x0, #1
    mov     x2, #16
    cmn     xzr, xzr                // C=0
    mov     x16, #4
    svc     #0x80
    b.cc    bad_guard_ok
    cmp     x0, #14
    b.ne    bad_guard_errno

    // write(1, challenge page end - 8, 16): readable head, unmapped tail -> EFAULT whole
    mov     x11, #0x3ff8
    add     x1, x19, x11
    mov     x0, #1
    mov     x2, #16
    cmn     xzr, xzr                // C=0
    mov     x16, #4
    svc     #0x80
    b.cc    bad_tail_ok
    cmp     x0, #14
    b.ne    bad_tail_errno

    // write(1, challenge, 0): 0, no record
    mov     x0, #1
    mov     x1, x19
    mov     x2, #0
    cmp     xzr, xzr                // C=1
    mov     x16, #4
    svc     #0x80
    b.cs    bad_zero_err
    cbnz    x0, bad_zero_len

    // unknown call 999: ENOSYS (78) with carry, and the kernel must record it
    mov     x0, #7
    cmn     xzr, xzr                // C=0
    mov     x16, #999
    svc     #0x80
    b.cc    bad_unknown_ok
    cmp     x0, #78
    b.ne    bad_unknown_errno

    // getpid again: unchanged after the failures
    cmp     xzr, xzr                // C=1
    mov     x16, #20
    svc     #0x80
    b.cs    bad_pid2_err
    cmp     x0, x21
    b.ne    bad_pid2_val

    mov     x0, #37
    b       do_exit

bad_len:           mov x0, #100
                   b   do_exit
bad_pid_err:       mov x0, #101
                   b   do_exit
bad_pid_val:       mov x0, #102
                   b   do_exit
bad_pidw_err:      mov x0, #103
                   b   do_exit
bad_pidw_len:      mov x0, #104
                   b   do_exit
bad_null_ok:       mov x0, #105
                   b   do_exit
bad_null_errno:    mov x0, #106
                   b   do_exit
bad_guard_ok:      mov x0, #107
                   b   do_exit
bad_guard_errno:   mov x0, #108
                   b   do_exit
bad_tail_ok:       mov x0, #109
                   b   do_exit
bad_tail_errno:    mov x0, #110
                   b   do_exit
bad_zero_err:      mov x0, #111
                   b   do_exit
bad_zero_len:      mov x0, #112
                   b   do_exit
bad_unknown_ok:    mov x0, #113
                   b   do_exit
bad_unknown_errno: mov x0, #114
                   b   do_exit
bad_pid2_err:      mov x0, #115
                   b   do_exit
bad_pid2_val:      mov x0, #116
do_exit:
    mov     x16, #1
    svc     #0x80
    udf     #0
