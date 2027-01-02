/* L06 EL0 test program: linked at 0x44000000, header first (qemu/src/main.rs). */
OUTPUT_ARCH(aarch64)
ENTRY(_start)
SECTIONS
{
    . = 0x44000000;
    .l06hdr : { KEEP(*(.l06hdr)) }
    .text : { *(.text.start) *(.text .text.*) }
    .rodata : { *(.rodata .rodata.*) }
    .data ALIGN(0x1000) : { __data_start = .; *(.data .data.*) . = ALIGN(16); __data_end = .; }
    .bss : { *(.bss .bss.*) *(COMMON) . = ALIGN(16); __bss_end = .; }
    __data_file = __data_end - __data_start;
    __data_total = __bss_end - __data_start;
    /DISCARD/ : { *(.eh_frame*) *(.comment*) *(.note*) }
}
