OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    /* Above the 2 MiB QEMU virt reserves for its DTB at RAM base. */
    . = 0x40200000;
    .text : {
        KEEP(*(.text.start))
        *(.text .text.*)
    }
    .rodata ALIGN(0x4000) : { *(.rodata .rodata.*) }
    .data ALIGN(0x4000) : { *(.data .data.*) *(.got .got.*) }
    /* Page tables and user frames are 16 KiB-aligned statics in .bss. */
    .bss ALIGN(0x4000) (NOLOAD) : {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }
    .stack ALIGN(0x4000) (NOLOAD) : {
        . += 0x10000;
        __stack_top = .;
    }
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
