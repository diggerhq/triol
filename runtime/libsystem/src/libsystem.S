// Tirol guest libSystem (ticket C04). Original code, Apache-2.0.
//
// One flat arm64 Mach-O dylib, install name /usr/lib/libSystem.B.dylib.
// Exports exactly: ___chkstk_darwin, _write, _getpid, _exit, __exit, ___error.
//
// Raw kernel convention (spec/arm64 facts bsd.*, contracts v0 "A02 facts"):
//   svc #0x80, x16 = BSD number, arguments in x0.., result in x0,
//   PSTATE.C set on failure with a positive errno in x0.
// C convention (AAPCS64 as used by Apple, spec/arm64 lib.stub):
//   on failure store the errno in the calling thread's errno and return -1;
//   on success return x0 unchanged and leave errno alone.
//
// Per-thread errno (Tirol-defined, not Darwin's TSD layout):
//   TPIDRRO_EL0 == 0  -> the initial thread; errno lives in a private static word.
//   TPIDRRO_EL0 != 0  -> address of a 16-byte aligned Tirol thread block set by the
//                        kernel; errno is the 32-bit int at offset 8 (slot 1).
// No SP adjustment or x18 use. The probe also uses x17.

        .section __TEXT,__text,regular,pure_instructions
        .p2align 2

        .globl _write
_write:
        mov     x16, #4
        svc     #0x80
        b.cs    Lcerror
        ret

        .globl _getpid
_getpid:
        mov     x16, #20
        svc     #0x80
        b.cs    Lcerror
        ret

        .globl _exit
        .globl __exit
_exit:
__exit:
        mov     x16, #1
        svc     #0x80
        // exit must not return; if the kernel resumes us, stop here instead.
        brk     #0xc04

        .globl ___error
___error:
        mrs     x0, TPIDRRO_EL0
        cbz     x0, 1f
        add     x0, x0, #8
        ret
1:      adrp    x0, _tirol_errno_main@PAGE
        add     x0, x0, _tirol_errno_main@PAGEOFF
        ret

// Shared error tail: x0 holds the positive errno from the kernel.
Lcerror:
        mrs     x9, TPIDRRO_EL0
        cbz     x9, 1f
        add     x9, x9, #8
        b       2f
1:      adrp    x9, _tirol_errno_main@PAGE
        add     x9, x9, _tirol_errno_main@PAGEOFF
2:      str     w0, [x9]
        mov     x0, #-1
        ret

        .section __DATA,__data
        .p2align 3
        .private_extern _tirol_errno_main
_tirol_errno_main:
        .quad   0

// The caller supplies a byte count in x9 and allocates the frame itself.
// Touch every 4 KiB down to the exact endpoint, including a partial last
// interval. This crosses no 16 KiB guard without a load. Never write below SP.
.text
.p2align 2
.globl ___chkstk_darwin
___chkstk_darwin:
    cbz x9, 3f
    mov x16, sp
    mov x17, x9
1:  cmp x17, #4096
    b.ls 2f
    sub x16, x16, #4096
    ldrb wzr, [x16]
    sub x17, x17, #4096
    b 1b
2:  sub x16, x16, x17
    ldrb wzr, [x16]
3:  ret
