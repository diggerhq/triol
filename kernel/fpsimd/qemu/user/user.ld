OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    /* The harness copies the flat image here and runs it at EL0 (MMU off). */
    . = 0x41000000;
    .text : { KEEP(*(.text.start)) *(.text .text.*) }
    .rodata ALIGN(16) : { *(.rodata .rodata.*) }
    .data ALIGN(16) : { *(.data .data.*) }
    .bss ALIGN(16) : { *(.bss .bss.*) *(COMMON) }
    /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
