/* H01 probe: one flat, position-independent image starting with the header. */
ENTRY(_head)
SECTIONS
{
    . = 0;
    .text : { KEEP(*(.text.head)) *(.text*) }
    .rodata : { *(.rodata*) }
    . = ALIGN(8);
    _image_end = .;
    /DISCARD/ : { *(.data*) *(.bss*) *(.comment) *(.note*) }
}
