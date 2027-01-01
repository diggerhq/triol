OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    /* Above the 2 MiB QEMU virt reserves for its DTB at RAM base. Every
       boundary below is 16 KiB aligned: each range gets one B01 permission. */
    . = 0x40200000;
    __text_start = .;
    .text : {
        KEEP(*(.text.start))
        *(.text .text.*)
    }
    .rodata ALIGN(0x4000) : {
        __rodata_start = .;
        *(.rodata .rodata.*)
    }
    .data ALIGN(0x4000) : {
        __data_start = .;
        *(.data .data.*) *(.got .got.*)
    }
    .bss ALIGN(0x4000) (NOLOAD) : {
        __bss_start = .;
        /* User frames: kernel alias read-only, see build_tables. */
        . = ALIGN(0x4000);
        __user_start = .;
        *(.bss.tirol_user_frames)
        . = ALIGN(0x4000);
        __user_end = .;
        /* Page-table pool and other statics: kernel RW. */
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
