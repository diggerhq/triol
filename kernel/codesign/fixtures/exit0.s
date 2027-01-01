// K08 fixture (original): exit(0) via the BSD trap, padded so __TEXT spans several
// signature pages. Assembled with llvm-mc and linked, ad-hoc linker-signed, by ld64.lld.
.section __TEXT,__text,regular,pure_instructions
.globl _main
.p2align 2
_main:
  mov x0, #0
  mov x16, #1
  svc #0x80
  .space 40000, 0xd5
