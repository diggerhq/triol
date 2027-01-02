// SPDX-License-Identifier: Apache-2.0
// ARM64 Linux user-mode transport test. Preserve the distance from the code
// to the two GOT entries. Only those entries are supplied by this test.
.text
.balign 16384
image:
    .incbin "libswiftAppKit.dylib", 0, 16384
#ifdef SWAP
    .quad record_beep, record_launch
#else
    .quad record_launch, record_beep
#endif

.global _start
_start:
    mov w0, #2
    adr x1, args
    bl image + LAUNCH
    cmn w0, #19
    b.ne failed
    mov x20, #0x431
    bl image + BELL
    cmp x20, #0x431
    b.ne failed
    adr x9, calls
    ldr w10, [x9]
    cmp w10, #2
    b.ne failed
    mov w0, #0
    b exit
failed:
    mov w0, #71
exit:
    mov x8, #93
    svc #0

record_launch:
    cmp w0, #2
    b.ne failed
    adr x9, args
    cmp x1, x9
    b.ne failed
    adr x9, calls
    ldr w10, [x9]
    cbnz w10, failed
    mov w10, #1
    str w10, [x9]
    mov w0, #-19
    ret

record_beep:
    adr x9, calls
    ldr w10, [x9]
    cmp w10, #1
    b.ne failed
    mov w10, #2
    str w10, [x9]
    ret

.data
.balign 8
args:
    .quad program, option, 0
program:
    .asciz "example"
option:
    .asciz "--check"
.balign 4
calls:
    .word 0
