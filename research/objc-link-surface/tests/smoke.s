// N01-3 stub smoke test (original). Calls objc_getClass("NSObject") and
// objc_msgSend, and holds a pointer to the NSObject class object, so a
// link against libobjc.tbd needs the function exports and the objc-classes
// entry. Assemble: llvm-mc -triple arm64-apple-macosx11 -filetype=obj
        .section __TEXT,__text,regular,pure_instructions
        .globl _main
        .p2align 2
_main:
        stp x29, x30, [sp, #-16]!
        adrp x0, Lname@PAGE
        add x0, x0, Lname@PAGEOFF
        bl _objc_getClass
        mov x1, #0
        bl _objc_msgSend
        mov w0, #0
        ldp x29, x30, [sp], #16
        ret
        .section __TEXT,__cstring,cstring_literals
Lname:  .asciz "NSObject"
        .section __DATA,__data
        .p2align 3
Lcls:   .quad "_OBJC_CLASS_$_NSObject"
.subsections_via_symbols
