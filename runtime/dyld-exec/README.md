# runtime/dyld-exec — L02's dyld on the real kernel (L02-3)

A launch shim that runs L02's guest dyld (`runtime/dyld`, worker/L02, pinned in `pins.json`)
on the real Tirol kernel pieces in QEMU instead of L02's harness (`runtime/dyld/harness`):

- **Load path**: C05/C06's controlled dynamic execution (`runtime/start`, `runtime/plan`):
  the launch store, `interp::resolve("/usr/lib/dyld")`, A12 `macho::parse` and the export trie
  for dyld's entry, the C05 stack block (`stack::build`), B08 `fpsimd` task state, EL0 entry.
- **Memory**: K02's Mach VM (`kernel/machvm`). dyld's `mmap`/`mprotect`/`munmap` become
  `Vm::allocate(FIXED)`/`protect`/`deallocate`; EL0 faults go to `Vm::fault`.
- **Everything else** dyld calls is served by the shim (`kernel/src/guest.rs`, `serve_svc`):
  `write` → `T0 DATA`, `getpid` → 77 (the harness value), `abort_with_payload` → `T0 SIGNAL n 6`.
  Any other BSD call or Mach trap is `T0 UNSUPPORTED n bsd_<n>` / `mach_trap_<n>` and ENOSYS.

## Run

```sh
./check.sh            # fmt, clippy, K02 repro tests, then tools/run.py
python3 -I tools/run.py --out out   # the QEMU part alone
```

`tools/run.py` extracts L02 at its pin (`git archive`), runs L02's own `tools/run.py` (the
harness reference, must be `RESULT PASS`), builds the same fixtures, layouts, args and
mutations for every L02 case into one kernel image, boots it once, and compares each case's
transcript with (a) the harness transcript of the same run and (b) L02's `vectors/v0.json`,
normalized with L02's own `normalize()`.

Record mapping (L02 harness `K` line → T0): `EXIT status=s` → `T0 EXIT N s`;
`EXIT signal=6` → `T0 SIGNAL N 6`; `T0 UNSUPPORTED 1 x` → `T0 UNSUPPORTED N x`. Other harness
`K` lines (its own VM bookkeeping) have no real-kernel counterpart and are not compared.

## Evidence (2027-01-01, QEMU 11.1, rust 1.90.0, LLVM 21)

| | result |
|---|---|
| L02 harness at pin | PASS (20 steps) |
| T0 stream well-formed, no PANIC, `CLEAN 0 0 objects=0 exec_frames=0`, `END` | PASS |
| 8 L02 negative cases, same as harness and as v0.json | PASS |
| 6 L02 positive cases | **FAIL**: identical to the harness for the first 68 of 80 lines (32 of 80 for the classic-fixup cases), then `T0 UNSUPPORTED N machvm_map_entries_full` and dyld aborts on `mprotect` |
| control: shim skips one `__TEXT` R-X `mprotect` (`--features neg-skip-text-rx`) | run FAILs, named check `wx_violation` (`T0 FAULT N WX_VIOLATION`) |
| control: store without `Inner.framework` | run FAILs, named check `missing_image` (`dyld[77]: Library not loaded:`) |

## Finding: K02's per-map entry cap (owner: K02, `kernel/machvm`)

dyld leaves three map entries per image (one RW `mmap`, then clips for `__TEXT` R-X and
`__LINKEDIT` R). K02 holds at most `MAX_ENTRIES` = 32 entries per map and `protect`'s clip
returns `KERN_RESOURCE_SHORTAGE` past that. With dyld, its store, handoff and stack already in
the map, L02's positive fixtures hit the cap at their 8th image. `repro/` is the minimal
failing example on K02's own host test configuration: 10 dyld-shaped images fit, the 11th is
refused (`cargo test --manifest-path repro/Cargo.toml -- --ignored` shows the failure).
The shim names the refusal `machvm_map_entries_full` instead of guessing a Mac errno.

## Other contract mismatches found

- C05 `interp::shape` requires the interpreter to export `__tirol_start`; L02's dyld exports
  `__dyld_start`. The shim finds the entry with A12 `macho::parse` + the export trie itself.
- C05's handoff block is `TSH0` (kernel-linked images); L02's dyld expects `TDH0` (dyld links).
  The shim encodes L02's `TDH0` layout.
- dyld's `abort_with_payload` has no T0 record; the shim emits `T0 SIGNAL n 6`, as C06/L07 do.

## Stubs

- L02, L02-1, L02-2 are unmerged: consumed by pinned commit (`pins.json`). L02-1
  (`runtime/dyld-fixups`) and L02-2 (`runtime/dyld-paths`) are host-side models that L02's
  dyld at its pin does not link; this slice pins them but does not exercise them.
- `getpid` returns the harness constant 77 so transcripts compare; no process table.
- L02's `0x7f01` frames diagnostic is answered with `Vm::resident_frames()`.
- Frames and page tables come from fixed pools in the shim (160 / 64 frames), not a kernel allocator.

## Layout

- `kernel/` — bare-metal shim (boot/MMU/console head from L07's K02 probe; `guest.rs` is the shim).
- `tools/run.py` — build, boot, grade. `pins.json` — pinned inputs.
- `repro/` — K02 minimal failing example (host).
- `evidence/` — `check.sh` log, raw serial and graded transcripts of the run above.
