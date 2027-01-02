/* L01 test harness: bare-metal ELF for QEMU virt, RAM at 0x40000000. */
ENTRY(_start)
SECTIONS {
  /* Above the 2 MiB QEMU virt keeps for its DTB at the RAM base. */
  . = 0x40200000;
  .text : {
    KEEP(*(.text.boot))
    . = ALIGN(16);
    __tlv_text_start = .;
    *tlv_c.o(.text*)
    *tlv_thunk.o(.text*)
    __tlv_text_end = .;
    *(.text*)
  }
  .rodata : { *(.rodata*) }
  .data : { *(.data*) *(.got*) }
  . = ALIGN(16);
  .bss : { __bss_start = .; *(.bss*) *(COMMON) . = ALIGN(16); __bss_end = .; }
  . = ALIGN(16);
  . += 0x80000; /* K01/F03 thread contexts are large */
  __el1_stack_top = .;
  . += 0x10000;
  __el0_stack_top = .;
  /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
