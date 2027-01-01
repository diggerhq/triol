// H03 decoy slice (original, Apache-2.0): a static executable that exits 99 at once.
// Built as arm64e and placed before the arm64 slice, so a loader that takes the first
// arm64-family slice runs this and fails the T0 run (EXIT 99, no DATA).
    .text
    .globl _main
    .p2align 2
_main:
    mov x0, #99
    mov x16, #1
    svc #0x80
1:  b 1b
