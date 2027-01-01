/* K08 guest harness for QEMU virt: loaded and entered at 0x40080000 (EL1, MMU off). */
OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    . = 0x40080000;
    .text : { KEEP(*(.text.boot)) *(.text .text.*) }
    .rodata : ALIGN(16) { *(.rodata .rodata.*) }
    .data : ALIGN(16384) { *(.data .data.*) }
    .bss : ALIGN(16) { *(.bss .bss.*) *(COMMON) }
    . = ALIGN(16);
    . += 0x40000;
    __stack_top = .;
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
