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
- Stops: the runtime sets x16 to a reason and executes `brk #0x4c01`; the kernel reports
  `T0 UNSUPPORTED <launch> <what>` (contracts v0 addendum) and ends the task. `what` is
  `tlv_unregistered_image` (1: a thunk still bound to `_tlv_bootstrap`), `tlv_arena_full`
  (2), `tlv_bad_key` (3) or `tlv_atexit_rounds` (4: destructors still registering after 8
  rounds). Any other `brk` is a plain trap, never a record.

**TSD keys, for the coordinator:** this ticket uses keys 0x70-0x7f (one per image, 16
images) and 0x80 (destructor list); a TSD needs ≥ 0x81 slots. Darwin's real split is
owned by the pthread ABI, not defined yet in Tirol; these move when it is.

## Stubs and what blocks the real TLS stage

C05 and K01 are on main, but jq's TLS stage cannot run through them yet, and the
reasons lie outside this path:

- **A12** (`runtime/plan/src/macho.rs:264`) refuses any image with
  `MH_HAS_TLV_DESCRIPTORS`: `tplan --main /usr/bin/jq --image /usr/bin/jq=<jq>` prints
  `"status":"unsupported","reason":"thread_local_variables"`, so C05's `launch()` stops
  before mapping.
- **C03** maps neither `__thread_vars`, `__thread_data` nor `__thread_bss`, and does not
  apply their thunk bind. **C05** does not call `tirol_tlv_register`. **C04** does not
  export `__tlv_bootstrap`.
- No kernel yet serves C05 launches and K01 calls together. C05's harness serves only
  exit, write and getpid, and K01's QEMU guest is a standalone kernel.

Until those land, the harness calls `tirol_tlv_register` with jq's own template and
descriptor (taken from the untouched binary by `ttlv --blob`), and its kernel gives each
EL0 thread a TSD in `TPIDRRO_EL0`, a timer-preempted round-robin scheduler and
`spawn/exit/yield`.

## Status

| Gate | Result |
|---|---|
| jq's TLS: plan of the untouched binary | pass (1 descriptor → `__tlv_bootstrap`, 4-byte zerofill) |
| c.tlv_access (`x += 1` through jq's descriptor → 1, initial thread) | pass in QEMU with the stubs |
| 4 preempted threads, per-thread values, destructors, teardown, reuse | pass in QEMU |
| Stops reported as `T0 UNSUPPORTED` (4 launches) | pass in QEMU |
| Negative control: one TLV block shared by two threads | caught by the per-thread value test |
| Mutants (12, incl. a half-template copy and a stop without its reason) | all caught |
| jq's TLS stage through the real C05 dyld path and K01 threads | blocked on A12, C03, C05, C04 and a combined kernel (see above) |
| Mac-built `__thread` program, 4 threads, against the Mac | pending: needs a Mac run |
