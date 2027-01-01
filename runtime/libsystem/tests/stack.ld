PHDRS {
  text PT_LOAD FLAGS(5);
  low PT_LOAD FLAGS(6);
  stack PT_LOAD FLAGS(6);
}
SECTIONS {
  . = 0x400000;
  .text : { *(.text*) } :text
  . = 0x800000;
  .low (NOLOAD) : { . += 0x4000; } :low
  /* A 16 KiB hole before the three writable pages. */
  . = 0x808000;
  .stack (NOLOAD) : { *(.stack) } :stack
}
