// K03 EL0 probe (original). Copied by the harness into one user code page; every
// reference is PC-relative. Two threads of one task:
//   main   x19 data page, x20 read-only target page, x21 alternate stack (32 KiB),
//          x22 exception port name, x23 MIG reply port name, sp main stack top
//   server x19 data page, x22 exception port name, sp its own stack top
// Port names arrive in registers: stand-in for mach_port_allocate and
// mig_get_reply_port until F04 serves them (README, Stubs). Every observation is a
// 32-byte record (u32 tag, u32 a, u64 b, u64 c, u64 d) written with write(1, rec, 32).

.macro k3sys n
    mov     x16, #\n
    svc     #0x80
.endm

.section .rodata.k03probe, "a"
.balign 16
.global k03_probe_start
k03_probe_start:

// rec: x0 tag, x1 a, x2 b, x3 c, x4 d, x9 buffer. Clobbers x0-x2, x16.
rec:
    str     w0, [x9]
    str     w1, [x9, #4]
    str     x2, [x9, #8]
    str     x3, [x9, #16]
    str     x4, [x9, #24]
    mov     x0, #1
    mov     x1, x9
    mov     x2, #32
    k3sys 4
    ret

// setports: w1 mask. task_set_exception_ports(mach_task_self(), mask, x22,
// MACH_EXCEPTION_CODES|EXCEPTION_DEFAULT, THREAD_STATE_NONE) as a MIG request with
// mach_msg(SEND|RCV). Returns the reply RetCode in w0.
setports:
    mov     w12, w1
    k3sys -28                         // task_self_trap
    add     x10, x19, #0x100
    mov     w11, #0x1513
    movk    w11, #0x8000, lsl #16
    str     w11, [x10]                  // complex, local make-send-once, remote copy-send
    mov     w11, #60
    str     w11, [x10, #4]
    str     w0, [x10, #8]               // remote: the task port
    str     w23, [x10, #12]             // local: reply port
    str     wzr, [x10, #16]
    mov     w11, #3413
    str     w11, [x10, #20]
    mov     w11, #1
    str     w11, [x10, #24]             // one descriptor
    str     w22, [x10, #28]
    str     wzr, [x10, #32]
    strh    wzr, [x10, #36]
    mov     w11, #20                    // MACH_MSG_TYPE_MAKE_SEND
    strb    w11, [x10, #38]
    strb    wzr, [x10, #39]             // port descriptor
    str     wzr, [x10, #40]
    mov     w11, #1
    str     w11, [x10, #44]             // NDR: little endian
    str     w12, [x10, #48]
    mov     w11, #1
    movk    w11, #0x8000, lsl #16
    str     w11, [x10, #52]
    mov     w11, #5
    str     w11, [x10, #56]
    mov     x0, x10
    mov     x1, #3
    mov     x2, #60
    mov     x3, #36
    mov     x4, x23
    mov     x5, #0
    mov     x6, #0
    k3sys -31                         // mach_msg_trap
    ldr     w0, [x10, #32]
    ret

// sigact: x0 signal, x1 handler, w2 flags.
sigact:
    add     x10, x19, #0x40
    str     x1, [x10]
    adr     x11, tramp
    str     x11, [x10, #8]
    str     wzr, [x10, #16]
    str     w2, [x10, #20]
    mov     x1, x10
    mov     x2, #0
    k3sys 46
    ret

// mask: x0 how, w1 set.
mask:
    add     x10, x19, #0x40
    str     w1, [x10]
    mov     x1, x10
    mov     x2, #0
    k3sys 48
    ret

.global k03_main
k03_main:
    add     x9, x19, #0
    // Alternate stack.
    add     x10, x19, #0x40
    str     x21, [x10]
    mov     x11, #32768
    str     x11, [x10, #8]
    str     wzr, [x10, #16]
    mov     x0, x10
    mov     x1, #0
    k3sys 53
    // Handlers.
    mov     x0, #11
    adr     x1, segv_h
    mov     w2, #0x41                   // SA_SIGINFO | SA_ONSTACK
    bl      sigact
    mov     x0, #14
    adr     x1, alrm_h
    mov     w2, #0
    bl      sigact
    mov     x0, #30
    adr     x1, usr_h
    mov     w2, #0x40
    bl      sigact
    mov     x0, #31
    adr     x1, usr_h
    mov     w2, #0x40
    bl      sigact
    // Negative: a mask with bit 0 is rejected.
    mov     w1, #1
    bl      setports
    mov     w1, w0
    mov     x0, #1
    mov     x2, #0
    mov     x3, #0
    mov     x4, #0
    add     x9, x19, #0
    bl      rec
    // EXC_MASK_BAD_ACCESS | EXC_MASK_CRASH to the exception port.
    mov     w1, #0x402
    bl      setports
    mov     w1, w0
    mov     x0, #1
    mov     x2, #1
    bl      rec

    // Fault 1: load from an unmapped address. The server declines; SIGSEGV runs on
    // the alternate stack and skips this instruction.
    mov     x11, #0xdead0000
    ldr     x12, [x11]
    mov     x0, #10
    mov     x1, #1
    bl      rec

    // Fault 2: store to the read-only page. The server mprotects it and replies
    // KERN_SUCCESS; the store is retried.
    mov     w11, #0x77
    str     w11, [x20]
    ldr     w1, [x20]
    mov     x0, #5
    bl      rec

    // SIGALRM through setitimer + sigsuspend.
    mov     x0, #1
    mov     w1, #0x2000                 // SIGALRM
    bl      mask
    add     x10, x19, #0x40
    stp     xzr, xzr, [x10]             // it_interval 0
    str     xzr, [x10, #16]             // it_value 0 s
    mov     w11, #50000
    str     x11, [x10, #24]             // 50000 us (tv_usec + pad)
    mov     x0, #0
    mov     x1, x10
    mov     x2, #0
    k3sys 83
    mov     x0, #0
    k3sys 111                         // sigsuspend(empty)
    cset    x2, cs
    mov     w1, w0
    mov     x0, #8
    bl      rec

    // Blocked SIGUSR1: posted, pending, delivered at unblock.
    mov     x0, #1
    mov     w1, #0x20000000
    bl      mask
    k3sys 20
    mov     x1, #30
    mov     x2, #1
    k3sys 37
    mov     x0, #10
    mov     x1, #2
    bl      rec
    add     x0, x19, #0x60
    k3sys 52
    ldr     w1, [x19, #0x60]
    mov     x0, #9
    bl      rec
    mov     x0, #2
    mov     w1, #0x20000000
    bl      mask
    mov     x0, #10
    mov     x1, #3
    bl      rec

    // __pthread_kill(mach_thread_self(), SIGUSR2).
    k3sys -27
    mov     x1, #31
    k3sys 328
    mov     x0, #10
    mov     x1, #4
    bl      rec

    // An entry point K03 does not serve: ITIMER_VIRTUAL.
    mov     x0, #1
    add     x1, x19, #0x40
    mov     x2, #0
    k3sys 83
    cset    x2, cs
    mov     w1, w0
    mov     x0, #11
    bl      rec

    // Uncaught: SIGSEGV back to default, fault again. The task dies.
    mov     x0, #11
    mov     x1, #0
    mov     w2, #0
    bl      sigact
    mov     x11, #0xdead0000
    ldr     x12, [x11]
    brk     #0xdead

// _sigtramp stand-in: x0 handler, x1 infostyle, x2 sig, x3 siginfo, x4 uctx, x5 token.
tramp:
    mov     x24, x1
    mov     x25, x4
    mov     x26, x5
    mov     x17, x0
    mov     x0, x2
    mov     x1, x3
    mov     x2, x4
    blr     x17
    mov     x0, x25
    mov     x1, x24
    mov     x2, x26
    k3sys 184
    brk     #0xbad

// segv_h(sig, info, uctx): record signo, si_code, si_addr and whether we run on the
// alternate stack, then resume after the faulting instruction.
segv_h:
    stp     x29, x30, [sp, #-16]!
    mov     x12, x1
    mov     x13, x2
    mov     x0, #0
    add     x1, x19, #0x280
    k3sys 53
    ldr     w4, [x19, #0x290]           // ss_flags
    ldr     x14, [x13, #48]             // uc_mcontext
    ldr     x15, [x14, #272]            // pc
    add     x15, x15, #4
    str     x15, [x14, #272]
    add     x9, x19, #0x200
    mov     x0, #3
    ldr     w1, [x12]
    ldrsw   x2, [x12, #8]
    ldr     x3, [x12, #24]
    bl      rec
    ldp     x29, x30, [sp], #16
    ret

alrm_h:
    stp     x29, x30, [sp, #-16]!
    mov     w1, w0
    mov     x0, #6
    add     x9, x19, #0x200
    bl      rec
    ldp     x29, x30, [sp], #16
    ret

usr_h:
    stp     x29, x30, [sp, #-16]!
    mov     x12, x1
    mov     w1, w0
    mov     x0, #7
    ldrsw   x2, [x12, #8]
    ldrsw   x3, [x12, #12]
    add     x9, x19, #0x200
    bl      rec
    ldp     x29, x30, [sp], #16
    ret

// Exception server: receive, record, decide, reply; forever.
.global k03_server
k03_server:
    // Block every signal here, so process-directed signals pick the main thread.
    add     x10, x19, #0x9c0
    mvn     w11, wzr
    str     w11, [x10]
    mov     x0, #3                      // SIG_SETMASK
    mov     x1, x10
    mov     x2, #0
    k3sys   48
serve:
    add     x10, x19, #0x800
    mov     x0, x10
    mov     x1, #2
    mov     x2, #0
    mov     x3, #256
    mov     x4, x22
    mov     x5, #0
    mov     x6, #0
    k3sys -31
    add     x10, x19, #0x800
    ldr     w11, [x10, #60]             // exception
    ldr     x12, [x10, #68]             // code[0]
    ldr     x13, [x10, #76]             // code[1]
    ldr     w15, [x10, #20]             // msgh_id
    add     x9, x19, #0x980
    mov     x0, #2
    mov     w1, w11
    mov     x2, x12
    mov     x3, x13
    mov     w4, w15
    bl      rec
    mov     w17, #5                     // KERN_FAILURE
    cmp     x12, #2                     // KERN_PROTECTION_FAILURE
    b.ne    1f
    and     x0, x13, #~0x3fff
    mov     x1, #0x4000
    mov     x2, #3
    k3sys 74
    cset    x2, cs
    mov     w1, w0
    mov     x0, #4
    bl      rec
    mov     w17, #0
1:  add     x10, x19, #0x800
    add     x14, x19, #0x900
    mov     w11, #0x12
    str     w11, [x14]
    mov     w11, #36
    str     w11, [x14, #4]
    ldr     w11, [x10, #8]              // reply port
    str     w11, [x14, #8]
    str     wzr, [x14, #12]
    str     wzr, [x14, #16]
    add     w11, w15, #100
    str     w11, [x14, #20]
    str     wzr, [x14, #24]
    mov     w11, #1
    str     w11, [x14, #28]
    str     w17, [x14, #32]
    mov     x0, x14
    mov     x1, #1
    mov     x2, #36
    mov     x3, #0
    mov     x4, #0
    k3sys -31
    b       serve

.balign 16
.global k03_probe_end
k03_probe_end:
