/* L12 test harness (copied from runtime/libsystem_kernel): bare-metal ELF for QEMU virt, RAM at 0x40000000 (same entry and symbols
 * as runtime/libsystem/harness/link.ld). Code and read-only data sit in the first 2 MiB
 * block, mapped read-only for both ELs; everything writable starts at the next 2 MiB block,
 * so no page is both EL0-writable and EL1-executable (see mmu_on in kernel.c). */
ENTRY(_start)
SECTIONS {
  . = 0x40080000;
  .text : { KEEP(*(.text.boot)) *(.text*) }
  .rodata : { *(.rodata*) }
  ASSERT(. <= 0x40200000, "harness code and rodata must fit below 0x40200000")
  . = 0x40200000;
  .data : { *(.data*) }
  . = ALIGN(16);
  .bss : { __bss_start = .; *(.bss*) *(COMMON) . = ALIGN(16); __bss_end = .; }
  . = ALIGN(16);
  . += 0x10000;
  __el1_stack_top = .;
  . += 0x20000;
  __el0_stack_top = .;
  /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
