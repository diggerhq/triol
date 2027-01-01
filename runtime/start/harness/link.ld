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
  . += 0x40000;
  __el1_stack_top = .;
  ASSERT(. <= 0x47ff0000, "EL1 overlaps launch descriptor")
}
