/* L01 test harness: bare-metal ELF for QEMU virt, RAM at 0x40000000. */
ENTRY(_start)
SECTIONS {
  . = 0x40080000;
  .text : {
    KEEP(*(.text.boot))
    . = ALIGN(16);
    __tlv_text_start = .;
    *tlv*.o(.text*)
    __tlv_text_end = .;
    *(.text*)
  }
  .rodata : { *(.rodata*) }
  .data : { *(.data*) }
  . = ALIGN(16);
  .bss : { __bss_start = .; *(.bss*) *(COMMON) . = ALIGN(16); __bss_end = .; }
  . = ALIGN(16);
  . += 0x10000;
  __el1_stack_top = .;
  . += 0x10000;
  __el0_stack_top = .;
  /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
