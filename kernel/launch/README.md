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

## F08-4: initial-thread TSD and EL0 counter

`launch(pid, space, frame, tsd_va, backend)` does everything `from_prepared` does, then maps one
zeroed RW page (no exec) at `tsd_va` and writes `tsd_va` into slot 0. That page holds the
512-word TSD from `docs/decisions.md`: slot 0 is self, slot 1 is errno, slot 2 and up are
pthread keys. `tsd_va` must be nonzero, page-aligned and unmapped. Otherwise the call is
refused with `Reject::Tsd` and the space is destroyed. A backend failure returns
`Error::TsdMemory` and also destroys the space. The exit releases the page with the rest of the
space.

`Task::el0_regs()` returns `El0Regs { tpidrro_el0: tsd, cntkctl_el1: CNTKCTL_EL0VCTEN }`.
`arch::install` (aarch64, no_std; the crate's only `unsafe`) writes both registers and runs `isb`.
The kernel calls it before each `run_user`. Setting EL0VCTEN lets EL0 read CNTVCT_EL0 and
CNTFRQ_EL0. `from_prepared` still gives `tsd = 0` so B07 and C06 keep working unchanged. TSD for
threads created later belongs to K01/L06.

`qemu/` is a B06-derived kernel that launches through `tirol_launch::launch`. Launches 1 and 3
run `payloads/tsd.s` at EL0, and launch 2 runs A04's success program. The probe checks, in
order, and exits with the status in brackets on failure:

- TPIDRRO_EL0 is nonzero (101), 8-aligned (102) and slot 0 holds itself (103).
- Slots 1..511 are zero on entry (104).
- All 512 slots read back after writing (105).
- CNTFRQ_EL0 is nonzero (106).
- CNTVCT_EL0 never goes backwards (107) and advances (108).

It then echoes the challenge and exits 37. `qemu/check.sh` runs this through the T0 runner twice
with fresh challenges, then requires both negative controls to be rejected with their own T0
lines:

| Control | What it changes | Rejected with |
|---|---|---|
| `neg-no-tsd` | uses `from_prepared`, so TPIDRRO_EL0 stays 0 | `T0 EXIT 1 101` |
| `neg-counter-trap` | sets CNTKCTL_EL1 to 0 | `T0 FAULT 1 UNDEFINED` (ESR EC 0x18) |

Pinned hashes are in `qemu/vectors/f08-4-v0.json`. Output is in `vectors/f08-4-evidence.txt`.

## Evidence

`check.sh` runs on main (needs B05). The C05 part needs `runtime/start` (PR 41) and prints
`NOT RUN` without it.

- `tests/launch.rs` (main): a B05 static launch and the same image prepared by hand through
  B05's backend, then passed to `from_prepared`, give equal frames, pages, handles and `Exit`,
  and leave no frames or ASIDs. 15 bad frames are refused, each with its own reason and with
  the space torn down: PC or SP unmapped, past the window, on the stack floor, in text or in the
  challenge page, misaligned; EL1 or masked SPSR; bad pid. An empty space is refused too.
- `tests/launch.rs` (F08-4): `launch` maps exactly one zeroed RW page at `tsd_va` with slot 0
  equal to `tsd_va`, and the exit releases it. It refuses a zero, unaligned or already-mapped
  `tsd_va` (text, stack, guard, challenge), each time tearing the space down. A `tsd_va` past
  the window gives `TsdMemory`.
- `MUTATE=1` (main): `tools/mutants.sh` plants 18 bugs (11 B07, 7 F08-4), and each fails
  `cargo test`.
- `qemu/check.sh` (F08-4): see above.
- `c05/tests/dynamic.rs` (with C05): C05's dynamic program launches and tears down cleanly, and
  the same 15 refusals hold on a C05-prepared space.
- `c05/tools/qemu.py` (with C05): the dynamic program goes through `from_prepared`
  (`c05/examples/qemu_c05.rs`) and runs in QEMU at EL0 at both C05 slide sets. It exits 37 via
  libSystem with `el1_traps=0`, and the serial output matches C05's reference launch. A bad SP
  and a bad PC are refused before anything is written. Output: `vectors/evidence.txt`.

## Stubs

- F08-4 QEMU kernel: `qemu/` builds the address space itself, following B05's v0 layout through
  the `Backend`, because C06 (`integration/dynamic`) still calls `from_prepared`. C06 switching
  to `launch` plus `arch::install` is a proposed child ticket. C05's harness also leaves
  TPIDRRO_EL0 at 0.

- FP/SIMD: the QEMU step enables FP through C05's harness kernel (`runtime/start/harness`,
  CPACR_EL1 write), a test double. It is replaced by **B08** (`kernel/fpsimd`).
- B05 task type: B05's `Task` can't be built outside `launch`, so B07 has its own `Task` that
  reuses B05's handles, backend and `Exit`. This goes away when B05 adds
  `Task::from_parts(pid, space, frame, handles)`.
