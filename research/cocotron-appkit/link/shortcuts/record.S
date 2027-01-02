// SPDX-License-Identifier: Apache-2.0
// Linux transport for the linked Darwin instructions. Test-only bindings.
.text
.balign 16384
image:
#include "image.inc"
#include "calls.inc"

.macro checkMod name, value
    bl image + \name
    mov x9, #\value
    cmp x0, x9
    b.ne failed
.endm

.macro checkKey name, bytes, tag, action
    mov x8, sp
    str xzr, [sp]
    str xzr, [sp, #8]
    str x26, [sp, #16]
    bl image + \name
    ldp x9, x10, [sp]
    mov x11, #(\bytes & 65535)
    movk x11, #(\bytes >> 16), lsl #16
    cmp x9, x11
    b.ne failed
    movz x11, #\tag, lsl #48
    cmp x10, x11
    b.ne failed
    ldr x9, [sp, #16]
.if \action
    cbnz x9, failed
.else
    cmp x9, x26
    b.ne failed
.endif
.endm

.macro metadata accessor, descriptor, size, meta, table
    mov x0, #0
    bl image + \accessor
    cbnz x1, failed
    mov \meta, x0
    ldp x9, x10, [x0]
    cmp x9, #0x200
    b.ne failed
    adr x11, image + \descriptor
    cmp x10, x11
    b.ne failed
    ldur \table, [x0, #-8]
    ldp x9, x10, [\table, #64]
    cmp x9, #\size
    b.ne failed
    cmp x10, #\size
    b.ne failed
.endm

.macro copyValue dest, src, meta, table
    add x0, sp, #\dest
    add x1, sp, #\src
    mov x2, \meta
    ldr x9, [\table, #16]
    blr x9
.endm

.macro destroy offset, meta, table
    add x0, sp, #\offset
    mov x1, \meta
    ldr x9, [\table, #8]
    blr x9
.endm

.global _start
_start:
    sub sp, sp, #96
    mov x26, #1
#include "tests.inc"
    metadata keyMeta, keyDesc, 16, x21, x22
    metadata shortcutMeta, shortcutDesc, 24, x23, x24
    adr x9, image + modDesc
    ldrb w9, [x9]
    and w9, w9, #31
    cmp w9, #17
    b.ne failed

    // Ghostty's inline 'p', then a sentinel standing in for owned storage.
    mov x0, #112
    mov x1, #0xe100000000000000
    mov x8, sp
    bl image + makeKey
    mov x20, sp
    bl image + character
    cmp x0, #112
    b.ne failed
    mov x9, #0xe100000000000000
    cmp x1, x9
    b.ne failed
    destroy 0, x21, x22

    mov x0, #42
    mov x1, #0x100000000
    mov x8, sp
    bl image + makeKey
    copyValue 16, 0, x21, x22
    destroy 0, x21, x22
    mov x0, #0x120000
    bl image + raw
    mov x1, x0
    add x0, sp, #16
    add x8, sp, #32
    bl image + makeShortcut
    add x0, sp, #32
    mov w1, #1
    mov x2, x23
    ldr x9, [x24, #48]
    blr x9
    cbnz w0, failed
    copyValue 64, 32, x23, x24
    destroy 32, x23, x24
    add x20, sp, #64
    bl image + getMods
    mov x9, #0x120000
    cmp x0, x9
    b.ne failed
    mov x8, sp
    bl image + getKey
    destroy 64, x23, x24
    mov x20, sp
    bl image + character
    cmp x0, #42
    b.ne failed
    mov x9, #0x100000000
    cmp x1, x9
    b.ne failed
    mov x0, x1
    bl release
    destroy 0, x21, x22
    adr x9, count
    ldr w10, [x9]
    cbnz w10, failed
    // Ghostty queries the single-payload enum tag for optional shortcuts.
    add x0, sp, #64
    mov w1, #1
    mov w2, #1
    mov x3, x23
    ldr x9, [x24, #56]
    blr x9
    add x0, sp, #64
    mov w1, #1
    mov x2, x23
    ldr x9, [x24, #48]
    blr x9
    cmp w0, #1
    b.ne failed
    mov w0, #0
    b exit

// The sentinel starts with one owned reference.
// The recorder ignores immediate values just as the runtime would.
retain:
    tbnz x0, #63, done
    mov x9, #0x100000000
    cmp x0, x9
    b.ne failed
#ifndef BROKEN
    adr x9, count
    ldr w10, [x9]
    cbz w10, failed
    add w10, w10, #1
    str w10, [x9]
#endif
    ret
release:
    tbnz x0, #63, done
    mov x9, #0x100000000
    cmp x0, x9
    b.ne failed
    adr x9, count
    ldr w10, [x9]
    cbz w10, failed
    sub w10, w10, #1
    str w10, [x9]
done:
    ret
failed:
    mov w0, #71
exit:
    mov x8, #93
    svc #0
// No call to the runtime's integer witness table is expected.
intWitness:
    brk #0

.data
.balign 4
count:
    .word 1
