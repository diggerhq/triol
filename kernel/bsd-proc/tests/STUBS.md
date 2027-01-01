# Stubs (K11-3)

Every stand-in this crate's tests and guest use. None is a success claim for the
thing it stands in for.

| Stub | Stands in for | Where | Removed when |
|---|---|---|---|
| F06 `kernel/process` at `46905664448dd1e979299d8c86b4828e08fdb34e` | merged F06 (PR #166) | `tools/with-deps.sh` | F06 merges; delete the F06 lines of with-deps.sh |
| K11 `kernel/spawn` at `b3682d644f779e6bca9c3893c839aace2f03e84b` | merged K11 (PR #323) | `tools/with-deps.sh` | K11 merges; delete with-deps.sh |
| Test `Loader` (path → fixed entry pc/sp, no Mach-O mapping) | K12 loader / A06 address spaces | `tests/router.rs`, `qemu/` | a real loader implements `Loader` |
| Flat `UserMem` (one identity-mapped user range, no per-pid spaces) | A06 copy in/out per address space | `tests/router.rs`, `qemu/` | A06 adapter (proposed child) |
| MMU-off guest, EL0 programs linked into the kernel image | separate user address spaces | `qemu/` | A06 + loader |
| Direct `Router::route` call from the guest's vector handler | B02 chaining `Router::route` after its own table | `qemu/` | B02 owner wires it in `kernel/bsd` |
