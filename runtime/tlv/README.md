# runtime/tlv — thread-local variables (L01)

Darwin's `__thread` support for Tirol: the planner that reads a Mach-O image's TLV
sections, and the guest runtime (`_tlv_bootstrap`, `tlv_get_addr`, per-thread blocks,
`_tlv_atexit`, teardown). Original code; see PROVENANCE.json.

Run `./check.sh` (exit 0 = pass).

## Pieces

| Path | What |
|---|---|
| `src/` | `ttlv FILE [--blob OUT]`: v0 JSON plan of the image's TLV sections (template, descriptors, thunk binds); `no_std` library. Exit 0 ok, 1 fail, 2 unsupported. |
| `guest/` | The runtime, freestanding C + arm64 assembly, builds as Mach-O and ELF. |
| `harness/` | Test configuration only: a preemptive EL1 kernel (K01 stub) and the EL0 test program. |
| `tools/qemu.py` | Runs the harness in QEMU, compares with `vectors/v0.txt`, then runs the mutants. |
| `tests/plan.rs` | Planner tests on synthetic Mach-O fixtures. |
| `evidence/` | Clang output showing which registers compiled code keeps live across a TLV access. |

## The interface

- A descriptor is `{thunk, key, offset}`, 24 bytes, in `S_THREAD_LOCAL_VARIABLES`.
  In an untouched image its thunk is a bind to `__tlv_bootstrap` (libSystem), key and
  offset are file bytes, and `MH_HAS_TLV_DESCRIPTORS` is set.
- Code reaches a variable with `ldr x16,[x0]; blr x16`, x0 = descriptor in, address out.
  Clang keeps x1-x15 and q registers live across it, so the thunk preserves everything
  but x0, x16, x17, x30 and flags. The harness checks that on both paths.
- The loader, after binding, calls
  `tirol_tlv_register(init, init_size, size, align_log2, descs, count)` once per image.
  It validates the whole batch first (thunk is `_tlv_bootstrap`, key 0, offset < size,
  alignment ≤ 2^12), then assigns a key and points each thunk at `tlv_get_addr`.
- `tlv_get_addr` reads `TPIDRRO_EL0[key]` (the TSD array, as in C04); 0 means "not yet
  on this thread": the block is allocated, the template's initial bytes copied and the
  rest zeroed. `TPIDRRO_EL0 == 0` is the initial thread.
- A thread calls `_tlv_exit()` as it ends: `_tlv_atexit` destructors run newest first, in
  rounds (up to 8), then every block is freed.
- Traps (`brk`): 0x101 unregistered descriptor, 0x102 out of memory, 0x103 bad key,
  0x104 destructors still registering after 8 rounds.

**TSD keys, for the coordinator:** this ticket uses keys 0x70-0x7f (one per image, 16
images) and 0x80 (destructor list); a TSD needs ≥ 0x81 slots. Darwin's real split is
owned by the pthread ABI, not defined yet in Tirol; these move when it is.

## Stubs

- **C05** (dyld interpreter, PR 41, not merged): nothing calls `tirol_tlv_register` from a
  real load yet. The harness does it with jq's own template and descriptor, taken from
  the untouched binary by `ttlv --blob`.
- **K01** (threads, not started): the harness kernel gives each EL0 thread a TSD in
  `TPIDRRO_EL0`, a timer-preempted round-robin scheduler and `spawn/exit/yield`.

## Status

| Gate | Result |
|---|---|
| jq's TLS: plan of the untouched binary | pass (1 descriptor → `__tlv_bootstrap`, 4-byte zerofill) |
| c.tlv_access (`x += 1` through jq's descriptor → 1, initial thread) | pass in QEMU with the stubs |
| 4 preempted threads, per-thread values, destructors, teardown, reuse | pass in QEMU |
| Negative control: one TLV block shared by two threads | caught by the per-thread value test |
| Mutants (10) | all caught |
| jq running unmodified in the guest | blocked on C05, K01 and A12 (`runtime/plan` rejects TLV sections) |
| Mac-built `__thread` program, 4 threads, against the Mac | pending: needs a Mac run |
