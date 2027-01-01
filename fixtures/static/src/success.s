// A04 success payload (also used for launch 3, the recovery run).
// Original code written for Tirol. No SDK, no libc, no data, no literal pools,
// no absolute addresses: every instruction is position independent.
//
// v0 launch convention: x0 = pointer to a read-only 16-byte challenge, x1 = 16.
// v0 synthetic BSD calls: svc #0x80, selector in x16, result in x0,
// carry set on failure with a positive errno in x0. exit=1, write=4, getpid=20.
//
// Carry is forced to the wrong value before every call, so a kernel that does
// not set or clear it explicitly is caught.  Exit status 37 only if all checks pass.

    .text
    .globl _start
_start:
    mov     x19, x0                 // challenge pointer
    mov     x20, x1                 // challenge length
    cmp     x20, #16
    b.ne    bad_len

    // getpid #1: must succeed with a positive pid
    cmp     xzr, xzr                // C=1 (a success must clear it)
    mov     x16, #20
    svc     #0x80
    b.cs    bad_pid1_err
    cmp     x0, #0
    b.le    bad_pid1_val
    mov     x21, x0

    // getpid #2: must succeed and match #1
    cmp     xzr, xzr                // C=1
    mov     x16, #20
    svc     #0x80
    b.cs    bad_pid2_err
    cmp     x0, x21
    b.ne    bad_pid2_val

    // write(1, challenge, 16): must return 16
    mov     x0, #1
    mov     x1, x19
    mov     x2, x20
    cmp     xzr, xzr                // C=1
    mov     x16, #4
    svc     #0x80
    b.cs    bad_write_err
    cmp     x0, #16
    b.ne    bad_write_len

    // write(1000, challenge, 16): descriptor 1000 is never open, must fail EBADF (9)
    mov     x0, #1000
    mov     x1, x19
    mov     x2, x20
    cmn     xzr, xzr                // C=0 (a failure must set it)
    mov     x16, #4
    svc     #0x80
    b.cc    bad_ebadf_none
    cmp     x0, #9
    b.ne    bad_ebadf_errno

    mov     x0, #37
    b       do_exit

bad_len:         mov x0, #64
                 b   do_exit
bad_pid1_err:    mov x0, #65
                 b   do_exit
bad_pid1_val:    mov x0, #66
                 b   do_exit
bad_pid2_err:    mov x0, #67
                 b   do_exit
bad_pid2_val:    mov x0, #68
                 b   do_exit
bad_write_err:   mov x0, #69
                 b   do_exit
bad_write_len:   mov x0, #70
                 b   do_exit
bad_ebadf_none:  mov x0, #71
                 b   do_exit
bad_ebadf_errno: mov x0, #72
do_exit:
    mov     x16, #1
    svc     #0x80
    udf     #0                      // exit returned: fault instead of running on
