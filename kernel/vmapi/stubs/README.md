# Stubs (speculative start ahead of B01)

F02 runs before B01 (`kernel/mmu/`) has merged. Nothing in `src/` stubs B01: the crate only
emits A06 `Action`s through A06's `HwSink`, which is the interface B01 is expected to consume.
What stands in for B01 in the evidence:

| Stand-in | Where | Replaced by |
|---|---|---|
| Recording `HwSink` (`Rec`) that stores actions instead of editing page tables | `tests/common/mod.rs` | B01 page-table adapter |
| QEMU probe runs the VM calls with the MMU off, against the A06 model only | `qemu/` | B01 + the kernel syscall path (D-series) |

No stub is counted as a passing gate. The VM calls are proven against the model; that the
hardware applies the actions is B01's evidence, not F02's.
