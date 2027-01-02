// SPDX-License-Identifier: Apache-2.0
.text
.balign 16384
image:
#include "image.inc"

.macro tag value
    mov x0, sp
    mov w1, #\value
    mov w2, #1
    mov x3, x22
    ldr x9, [x28, #56]
    blr x9
.endm

.global _start
_start:
    sub sp, sp, #96
    mov x0, #0
    bl image + meta
    cbnz x1, failed
    mov x22, x0
    ldp x9, x10, [x22]
    cmp x9, #0x200
    b.ne failed
    adr x11, image + descriptor
    cmp x10, x11
    b.ne failed
    ldur x28, [x22, #-8]
    ldp x9, x10, [x28, #64]
    cmp x9, #24
    b.ne failed
    cmp x10, #24
    b.ne failed

    // Ghostty 0x1000f88a0: Style(integerLiteral: 8) in optional storage.
    mov x8, sp
    mov x0, #8
    bl image + literal
    ldr x9, [sp]
    cmp x9, #8
    b.ne failed
    ldrb w9, [sp, #8]
    cbnz w9, failed
    ldr x9, [sp, #16]
    cbnz x9, failed
    mov w9, #1
    strb w9, [sp, #24]
    tag 0
    mov x0, sp
    mov w1, #1
    mov x2, x22
    ldr x9, [x28, #48]
    blr x9
    cbnz w0, failed
#ifdef BROKEN
    tag 1
#endif
    mov x0, sp
    add x8, sp, #32
    bl image + concentric
    ldr x9, [sp, #32]
    cmp x9, #8
    b.ne wrongMinimum
    ldrb w9, [sp, #40]
    cbnz w9, wrongMinimum
    ldr x9, [sp, #48]
    cmp x9, #1
    b.ne failed

    // Copy through the generated value witness and nest another level.
    mov x0, sp
    add x1, sp, #32
    mov x2, x22
    ldr x9, [x28, #16]
    blr x9
    tag 0
    mov x0, sp
    add x8, sp, #64
    bl image + concentric
    ldr x9, [sp, #64]
    cmp x9, #8
    b.ne failed
    ldr x9, [sp, #80]
    cmp x9, #2
    b.ne failed
    tag 1
    mov x0, sp
    add x8, sp, #64
    bl image + concentric
    ldrb w9, [sp, #72]
    cmp w9, #1
    b.ne failed
    ldr x9, [sp, #80]
    cmp x9, #1
    b.ne failed
    mov w0, #0
    b exit
wrongMinimum:
    mov w0, #71
    b exit
failed:
    mov w0, #72
exit:
    mov x8, #93
    svc #0
