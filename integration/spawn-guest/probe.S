// Minimal route probe only. A missing image must yield ENOENT without a child.
// Darwin arm64 BSD 244 arguments per kernel/bsd-proc/src/decode.rs.
.text
.globl _main
_main:
    sub sp, sp, #32
    mov x0, sp
    adrp x1, path@PAGE
    add x1, x1, path@PAGEOFF
    mov x2, #0
    stp x1, xzr, [sp, #16]
    add x3, sp, #16
    add x4, sp, #24
    mov x16, #244
    svc #0x80
    b.cc unexpected
    cmp x0, #2
    b.ne unexpected
    mov w0, #0
    b done
unexpected:
    mov w0, #91
done:
    add sp, sp, #32
    ret
.section __TEXT,__cstring,cstring_literals
path: .asciz "/bin/k11-absent"
// Keep the same non-lazy import surface as the C06 launcher fixture.
.data
.p2align 3
.quad _getpid
.quad _c06_pid_seen
