// Original arm64 caller for the stack probe from the linked Mach-O image.
// The only Linux operation is the test process exit under qemu-aarch64.
.text
.globl _start
_start:
    adrp x19, top
    mov sp, x19
    mov x0, #73
    mov x18, #91
    mov x9, #0
    bl probe
    mov x9, #0x1030
    bl probe
    mov x20, #0x1030
    cmp x20, x9
    b.ne fail
    mov x9, #0xc000
    bl probe
    cmp sp, x19
    b.ne fail
    cmp x0, #73
    b.ne fail
    cmp x18, #91
    b.ne fail
#ifdef CROSS
    // Both ends mapped, with an unmapped 16 KiB interval in between.
    mov x9, #20
    lsl x9, x9, #12
    bl probe
#endif
    mov x0, #0
    b finish
fail:
    mov x0, #1
finish:
    mov x8, #93
    svc #0

probe:
#ifdef NOOP
    ret
#else
    .incbin "build/probe-text.bin", PROBE_OFFSET
#endif

.section .stack,"aw",%nobits
.balign 16384
.space 49152
top:
