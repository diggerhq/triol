// L09 guest entry: the kernel sets sp and x0; clear the frame pointer and call C.
.section .text.start, "ax"
.global _start
_start:
    mov x29, #0
    mov x30, #0
    bl guest_main
1:  brk #1
    b 1b
