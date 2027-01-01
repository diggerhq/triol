// B04 original source: a one-function dylib for dynamic/main.s to import.
    .section __TEXT,__text,regular,pure_instructions
    .globl _b04_answer
    .p2align 2
_b04_answer:
    mov w0, #37
    ret
