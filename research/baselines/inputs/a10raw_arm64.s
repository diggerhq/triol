// A10 original raw-call probe, arm64 Mach-O. Uses the provisional synthetic BSD convention from
// docs/contracts.md (svc #0x80, x16 selector, x0.. args): write(1, msg, 13) then exit(37).
// A runtime that only implements libSystem entry points, not raw traps, is expected to fail here.
    .globl _main
    .p2align 2
_main:
    mov x0, #1
    adrp x1, msg@PAGE
    add x1, x1, msg@PAGEOFF
    mov x2, #13
    mov x16, #4
    svc #0x80
    mov x0, #37
    mov x16, #1
    svc #0x80
    brk #1
    .section __TEXT,__cstring
msg: .ascii "A10 RAW OK\n\n\n"
