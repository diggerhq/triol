/* K05 harness, adapted from drivers/virtio/link.ld (F09). MMU off, run at its physical address. */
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
        __stack_bottom = .;
        /* The guest reports the untouched part (K5 STACK); about 80 KiB are used. */
        . += 0x40000;
        __stack_top = .;
    }
    ASSERT(. <= 0x41000000, "harness overlaps the A01 input page")
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
