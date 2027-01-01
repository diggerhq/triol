// B04 original source: a tiny arm64 Mach-O main() calling one imported function.
// Linked by ld64.lld into a normal dynamic executable (LC_MAIN, LC_LOAD_DYLINKER,
// LC_LOAD_DYLIB) that the v0 static profile must reject.
    .section __TEXT,__text,regular,pure_instructions
    .globl _main
    .p2align 2
_main:
    stp x29, x30, [sp, #-16]!
    bl _b04_answer
    ldp x29, x30, [sp], #16
    ret
