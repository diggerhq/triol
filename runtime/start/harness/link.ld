ENTRY(_start)
SECTIONS
{
  . = 0x40080000;
  .text : { KEEP(*(.text.boot)) *(.text*) }
  .rodata : { *(.rodata*) }
  .data : { *(.data*) }
  .bss (NOLOAD) : ALIGN(16384) {
    __bss_start = .;
    *(.bss*) *(COMMON)
    . = ALIGN(16);
    __bss_end = .;
  }
  . = ALIGN(16);
  . += DEFINED(EL1_STACK) ? EL1_STACK : 0x40000;
  __el1_stack_top = .;
  ASSERT(. <= (DEFINED(DESC_START) ? DESC_START : 0x47fc0000), "EL1 overlaps launch descriptor")
}
