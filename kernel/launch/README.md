# kernel/launch — B07: launch a prepared address space

`from_prepared(pid, space, frame, backend)` starts a task from an A06 `AddressSpace` and an A07
`TrapFrame` that someone else prepared (C05's dynamic startup). B05's `launch` only starts static
A05 images, so this crate adds the second path without editing `kernel/tasks`.

Before entry it refuses, and destroys the space through the B05 `Backend`:

| Refusal | Condition |
|---|---|
| `Pid` | pid ≤ 0 |
| `Empty` | space has no mapped pages |
| `Spsr` | `spsr_el1 != USER_SPSR` (EL0t, no masked interrupts) |
| `PcAlign` / `PcNotExecutable` | PC not 4-aligned, or not mapped executable at EL0 |
| `SpAlign` / `SpNotWritable` | SP not 16-aligned, or `[sp-16, sp)` not mapped writable at EL0 |

The task gets B05's v0 handles (`Handles::v0`). `exit` closes them, destroys the space with
`Backend::destroy` and returns B05's `Exit`, the same shape as a B05 static launch.

## Evidence

`check.sh` (needs B05 and C05 in the tree; prints `BLOCKED` otherwise):

- `tests/launch.rs`: a B05 static launch and the same image prepared by hand then passed to
  `from_prepared` give equal frames, pages, handles and `Exit`, with no frames or ASIDs left over.
  C05's dynamic program launches and tears down cleanly. 15 bad frames (PC/SP outside or in the
  wrong part of the space, EL1 or masked SPSR, bad pid) and an empty space are refused, and no
  frames leak.
- `tools/qemu.py`: the C05 dynamic program goes through `from_prepared` (`examples/qemu_c05.rs`)
  and runs under QEMU at EL0 at both C05 slide sets. It exits 37 via libSystem with
  `el1_traps=0`, and the serial output matches the C05 reference launch. A bad SP and a bad PC
  are refused before anything is written. Output: `vectors/evidence.txt`.
- `MUTATE=1`: `tools/mutants.sh` plants 11 bugs; each must fail `cargo test`.

## Stubs

- FP/SIMD: the QEMU step enables FP through C05's harness kernel (`runtime/start/harness`,
  CPACR_EL1 write), a test double. It is replaced by **B08** (`kernel/fpsimd`).
- B05 task type: B05's `Task` can't be built outside `launch`, so B07 has its own `Task` that
  reuses B05's handles, backend and `Exit`. This goes away when B05 adds
  `Task::from_parts(pid, space, frame, handles)`.
