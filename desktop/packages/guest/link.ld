/* C06 kernel (copied from integration/raw B06). Linked in the TTBR1 half like the B01 harness: VMA = PA + KOFF.
 * QEMU loads by physical address (AT) and starts at the physical entry with the
 * MMU off. Code before the MMU is on runs at PA and reaches data PC-relatively. */
OUTPUT_ARCH(aarch64)
KOFF = 0xFFFF800000000000;
ENTRY(_start_phys)
PHDRS
{
    text PT_LOAD FLAGS(5);
    ro   PT_LOAD FLAGS(4);
    rw   PT_LOAD FLAGS(6);
}

SECTIONS
{
    /* Same physical base as A01: the first 2 MiB of RAM hold QEMU's DTB. */
    . = KOFF + 0x40200000;
    __kernel_start = .;
    /* The one page that stays identity-mapped while the MMU is switched on. */
    .text.boot : AT(ADDR(.text.boot) - KOFF) {
        __boot_start = .;
        KEEP(*(.text.boot))
        . = ALIGN(0x4000);
        __boot_end = .;
    } :text
    .text : AT(ADDR(.text) - KOFF) {
        *(.text .text.*)
        . = ALIGN(0x4000);
        __text_end = .;
    } :text
    .rodata : AT(ADDR(.rodata) - KOFF) {
        *(.rodata .rodata.*)
        . = ALIGN(0x4000);
        __rodata_end = .;
    } :ro
    .data : AT(ADDR(.data) - KOFF) {
        *(.data .data.*)
        *(.got .got.*)
    } :rw
    .bss ALIGN(0x4000) (NOLOAD) : AT(ADDR(.bss) - KOFF) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(0x4000);
        __bss_end = .;
    } :rw
    /* One unmapped page below the stack (kernel stack guard). */
    .guard (NOLOAD) : AT(ADDR(.guard) - KOFF) {
        __rw_end = .;
        . += 0x4000;
    } :rw
    .stack (NOLOAD) : AT(ADDR(.stack) - KOFF) {
        __stack_bottom = .;
        /* H03: 512 KiB (C06 has 128 KiB); debug-build frames of the image reader. */
        . += 0x80000;
        __stack_top = .;
    } :rw
    __kernel_end = .;
    _start_phys = _start - KOFF;
    ASSERT(__boot_end - __boot_start == 0x4000, "boot code exceeds one 16 KiB page")
    ASSERT(__kernel_end - KOFF <= 0x41000000, "kernel exceeds the bootstrap memory budget")
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
