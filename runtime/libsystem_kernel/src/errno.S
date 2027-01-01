// L04 libsystem_kernel: the cerror path and per-thread errno. Apache-2.0, original code.
//
// Every generated BSD stub is   movz x16,#n ; svc #0x80 ; b.hs <cerror> ; ret
// (A02 facts: carry set on failure with a positive errno in x0). The stub branches here
// without linking, so x30 still holds the stub's caller and `ret` returns straight to it.
//
// Per-thread storage (Tirol-defined, same layout as C04's runtime/libsystem):
//   TPIDRRO_EL0 == 0  -> the initial thread; private static words in this image.
//   TPIDRRO_EL0 != 0  -> a 16-byte aligned Tirol thread block set by the kernel:
//                        errno is the 32-bit int at offset 8 (slot 1),
//                        the MIG reply port is the 32-bit name at offset 16 (slot 2).
//
// _cerror and _cerror_nocancel are the same here: Tirol has no pthread cancellation yet.

        .text
        .p2align 2
        .globl _cerror
        .globl _cerror_nocancel
_cerror:
_cerror_nocancel:
        mrs     x9, TPIDRRO_EL0
        cbz     x9, 1f
        add     x9, x9, #8
        b       2f
1:      adrp    x9, _l04_errno_main@PAGE
        add     x9, x9, _l04_errno_main@PAGEOFF
2:      str     w0, [x9]
        mov     x0, #-1
        ret

        .p2align 2
        .globl ___error
___error:
        mrs     x0, TPIDRRO_EL0
        cbz     x0, 1f
        add     x0, x0, #8
        ret
1:      adrp    x0, _l04_errno_main@PAGE
        add     x0, x0, _l04_errno_main@PAGEOFF
        ret

        .data
        .p2align 3
        .private_extern _l04_errno_main
_l04_errno_main:
        .long   0
        .private_extern _l04_reply_port_main
_l04_reply_port_main:
        .long   0
