// Default disposition, single guest task. No buffered I/O or exit handlers.
.text
.p2align 2
.globl _abort
_abort:
    mov x16, #20           // getpid()
    svc #0x80
    b.cs Lfailed
    cmp w0, #0
    b.le Lfailed
    mov w1, #6             // SIGABRT
    mov w2, #1             // POSIX mode
    mov x16, #37           // kill(pid, signum, posix)
    svc #0x80
Lfailed:
    brk #0xf06             // refusal or unexpected resume is a fault
    b Lfailed
