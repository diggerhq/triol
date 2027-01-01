// H01 removable-media probe. Original code (Apache-2.0), see ../PROVENANCE.json.
//
// A position-independent AArch64 image with the arm64 Linux Image header so
// that any firmware implementing the Linux boot protocol (U-Boot `booti`,
// QEMU -kernel) can start it. Entry: x0 = device tree, MMU off, x1-x3 = 0.
// It only reads ID registers and the device tree header, writes one polled
// UART and parks. It never touches storage, never enables the MMU and never
// returns to firmware.
//
// Console is chosen at build time:
//   -DCONSOLE_PL011  -DUART_BASE=0x09000000   (QEMU virt)
//   -DCONSOLE_DW8250 -DUART_BASE=0xfeb50000   (RK3588 UART2, reg-shift 2,
//                                              baud set by firmware)
//
// Registers used after entry:
//   x19 = DTB pointer (from x0), x20 = UART base,
//   x21-x24 scratch for values to print, x30 link. No stack is used.

#if !defined(UART_BASE)
#error "define UART_BASE"
#endif

    .section .text.head, "ax"
    .globl _head
_head:
    b       start                   // code0
    .long   0                       // code1
    .quad   0                       // text_offset: 0, load anywhere 2 MiB aligned
    .quad   _image_end - _head      // image_size
    .quad   0x8                     // flags: LE, page size unspecified, anywhere
    .quad   0                       // res2
    .quad   0                       // res3
    .quad   0                       // res4
    .long   0x644d5241              // magic "ARM\x64"
    .long   0                       // res5 (no PE header)

    .text
start:
    msr     daifset, #0xf
    mov     x19, x0
    ldr     x20, =UART_BASE

    adr     x0, s_probe
    bl      puts

    adr     x0, s_el
    bl      puts
    mrs     x21, CurrentEL
    ubfx    x0, x21, #2, #2
    add     x0, x0, #'0'
    bl      putc
    bl      nl

    adr     x0, s_midr
    bl      puts
    mrs     x0, midr_el1
    bl      puthex
    bl      nl

    adr     x0, s_mmfr0
    bl      puts
    mrs     x22, id_aa64mmfr0_el1
    mov     x0, x22
    bl      puthex
    bl      nl

    adr     x0, s_pfr0
    bl      puts
    mrs     x0, id_aa64pfr0_el1
    bl      puthex
    bl      nl

    // TGran16, ID_AA64MMFR0_EL1[23:20]: 0 none, 1 supported, 2 with LPA2.
    adr     x0, s_tgran16
    bl      puts
    ubfx    x23, x22, #20, #4
    mov     x0, x23
    bl      puthexdigit
    bl      nl

    // Device tree header: big-endian magic 0xd00dfeed, totalsize at +4.
    adr     x0, s_dtb
    bl      puts
    mov     x0, x19
    bl      puthex
    cbz     x19, dtb_bad
    tst     x19, #7
    b.ne    dtb_bad
    ldr     w1, [x19]
    rev     w1, w1
    ldr     w2, =0xd00dfeed
    cmp     w1, w2
    b.ne    dtb_bad
    adr     x0, s_dtb_ok
    bl      puts
    ldr     w0, [x19, #4]
    rev     w0, w0
    bl      puthex
    bl      nl
    b       verdict
dtb_bad:
    adr     x0, s_dtb_bad
    bl      puts

verdict:
    adr     x0, s_v_ok
    cbnz    x23, 1f
    adr     x0, s_v_bad
1:  bl      puts
    adr     x0, s_end
    bl      puts
park:
    wfe
    b       park

// ---- console ---------------------------------------------------------
// putc: w0 = byte. Clobbers x9.
putc:
#if defined(CONSOLE_PL011)
1:  ldr     w9, [x20, #0x18]        // FR
    tbnz    w9, #5, 1b              // TXFF
    strb    w0, [x20]               // DR
#elif defined(CONSOLE_DW8250)
1:  ldr     w9, [x20, #0x14]        // LSR (index 5, reg-shift 2)
    tbz     w9, #5, 1b              // THRE
    str     w0, [x20]               // THR
#else
#error "define CONSOLE_PL011 or CONSOLE_DW8250"
#endif
    ret

// nl: LF only (contract: ASCII lines with LF endings). Clobbers x0, x9, x10.
nl:
    mov     x10, x30
    mov     w0, #'\n'
    bl      putc
    ret     x10

// puts: x0 = NUL-terminated string. Clobbers x0, x9, x11, x12.
puts:
    mov     x12, x30
    mov     x11, x0
1:  ldrb    w0, [x11], #1
    cbz     w0, 2f
    bl      putc
    b       1b
2:  ret     x12

// puthexdigit: low nibble of x0. Clobbers x0, x9, x13.
puthexdigit:
    mov     x13, x30
    and     x0, x0, #0xf
    cmp     x0, #10
    add     x9, x0, #'0'
    add     x0, x0, #('a' - 10)
    csel    x0, x9, x0, lo
    bl      putc
    ret     x13

// puthex: "0x" + 16 lower-case hex digits of x0. Clobbers x0, x9, x13-x16.
puthex:
    mov     x16, x30
    mov     x14, x0
    mov     w0, #'0'
    bl      putc
    mov     w0, #'x'
    bl      putc
    mov     x15, #60
1:  lsr     x0, x14, x15
    bl      puthexdigit
    subs    x15, x15, #4
    b.ge    1b
    ret     x16

    .section .rodata, "a"
s_probe:   .asciz "H01 PROBE v=0\n"
s_el:      .asciz "H01 EL "
s_midr:    .asciz "H01 MIDR "
s_mmfr0:   .asciz "H01 MMFR0 "
s_pfr0:    .asciz "H01 PFR0 "
s_tgran16: .asciz "H01 TGRAN16 "
s_dtb:     .asciz "H01 DTB "
s_dtb_ok:  .asciz " MAGIC ok SIZE "
s_dtb_bad: .asciz " MAGIC bad\n"
s_v_ok:    .asciz "H01 VERDICT granule16k_supported\n"
s_v_bad:   .asciz "H01 VERDICT granule16k_unsupported\n"
s_end:     .asciz "H01 END\n"
    .balign 8
    .ltorg
