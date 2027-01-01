# Stubs

None. The B01 stand-ins (a recording `HwSink` and a model-only QEMU probe) were replaced by
B01's `kernel/mmu` after it merged (e35f293).

Known limit, not a stub: the QEMU probe keeps the MMU off, so B01's tables are checked by its
software walker and alias checker rather than by a hardware translation. See README `Evidence`.
