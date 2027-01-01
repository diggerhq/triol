OUTPUT_ARCH(aarch64)
ENTRY(_start)
PHDRS
{
    text PT_LOAD FLAGS(5);
    ro   PT_LOAD FLAGS(4);
    rw   PT_LOAD FLAGS(6);
}

SECTIONS
{
    /* Same physical placement as kernel/boot and kernel/uefi/probe: the stub loads PT_LOAD at p_paddr. */
    . = 0x40200000;
    __kernel_start = .;
    .text : {
        KEEP(*(.text.boot))
        *(.text .text.*)
    } :text
    .rodata ALIGN(0x4000) : {
        *(.rodata .rodata.*)
    } :ro
    .data ALIGN(0x4000) : {
        *(.data .data.*)
        *(.got .got.*)
    } :rw
    .bss ALIGN(0x4000) (NOLOAD) : {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    } :rw
    .stack ALIGN(0x4000) (NOLOAD) : {
        __stack_bottom = .;
        . += 0x20000;
        __stack_top = .;
    } :rw
    __kernel_end = .;
    ASSERT(__kernel_end <= 0x41000000, "kernel exceeds the bootstrap memory budget")
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
