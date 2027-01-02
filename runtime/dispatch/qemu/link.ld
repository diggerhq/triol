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
    .rodata ALIGN(0x1000) : { *(.rodata .rodata.*) }
    .data ALIGN(0x1000) : { *(.data .data.*) *(.got .got.*) }
    .bss ALIGN(0x1000) (NOLOAD) : {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }
    .stack ALIGN(0x1000) (NOLOAD) : {
        . += 0x80000; /* 512 KiB: F03 contexts are large and debug builds copy them */
        __stack_top = .;
    }
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
