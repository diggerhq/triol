ENTRY(_start)
SECTIONS {
  . = 0x40200000;
  .text : { KEEP(*(.text.entry)) *(.text*) }
  .rodata : { *(.rodata*) }
  .data : { *(.data*) *(.got*) }
  .bss (NOLOAD) : { *(.bss*) }
  . = ALIGN(16);
  . += 0x1000000;
  stack_top = .;
}
