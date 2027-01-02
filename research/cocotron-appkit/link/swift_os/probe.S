// SPDX-License-Identifier: Apache-2.0
// The ELF linker places image at 0x400000. Only internal data pointers
// are slid. No runtime dependency is bound or called by this probe.
.text
.balign 16384
image:
    .incbin "slid.bin"

.global _start
_start:
    mov x0, #0
    bl image + ACCESSOR
    cbnz x1, bad_metadata
    adr x9, image + METADATA
    cmp x0, x9
    b.ne bad_metadata
    ldr x10, [x0]
    cmp x10, #0x200                 // struct
    b.ne bad_metadata
    ldr x10, [x0, #8]
    adr x11, image + DESCRIPTOR
    cmp x10, x11
    b.ne bad_metadata

    // Follow the same indirection as Ghostty main + 0x24.
    ldur x22, [x0, #-8]
    ldp x8, x9, [x22, #64]
    cmp x8, #8
    b.ne bad_metadata
    cmp x9, #8
    b.ne bad_metadata
    ldr w10, [x22, #80]
    and w11, w10, #255
    cmp w11, #7
    b.ne bad_metadata
    tbz w10, #16, bad_metadata      // non-POD, requires destruction
    tbnz w10, #17, bad_metadata     // fits inline

    bl image + INFO
    cmp w0, #1
    b.ne bad_level
    bl image + DEBUG
    cmp w0, #2
    b.ne bad_level
    bl image + ERROR_LEVEL
    cmp w0, #16
    b.ne bad_level
    bl image + FAULT
    cmp w0, #17
    b.ne bad_level
    mov w0, #0
    b exit
bad_metadata:
    mov w0, #71
    b exit
bad_level:
    mov w0, #72
exit:
    mov x8, #93
    svc #0
