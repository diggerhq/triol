/* AZ07 netvsc harness. Linked and run at its physical address with the MMU off (see README). */
OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    /* Same physical base as A01: the first 2 MiB of RAM hold QEMU's DTB. */
    . = 0x40200000;
    .text : { KEEP(*(.text.boot)) *(.text .text.*) }
    .rodata : ALIGN(16) { *(.rodata .rodata.*) }
    .data : ALIGN(16) { *(.data .data.*) *(.got .got.*) }
    .bss (NOLOAD) : ALIGN(4096) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }
    .stack (NOLOAD) : ALIGN(4096) {
        . += 0x40000;
        __stack_top = .;
    }
    ASSERT(. <= 0x41000000, "harness overlaps the A01 input page")
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
