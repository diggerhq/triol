# H03 decoy slice (original, Apache-2.0): a static x86_64 executable that exits 99.
    .text
    .globl _main
_main:
    movl $0x2000001, %eax
    movl $99, %edi
    syscall
    hlt
