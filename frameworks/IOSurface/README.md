# tirol-iosurface (Q06)

IOSurface for Tirol: shared pixel buffers for CoreAnimation and Metal. `no_std`,
`forbid(unsafe_code)`, no allocation, no external crates.

A surface is one K02 named memory entry (`kernel/machvm`, `MAP_MEM_NAMED_CREATE`) plus its
layout, a global id, lock state and a seed. Every task that holds a surface has one shared
mapping of the entry (`VM_INHERIT_SHARE`, tagged `VM_MEMORY_IOSURFACE` = 88), so a store in
one task is the same physical byte in every other. Another task reaches a surface:

- by id, only if the surface was created global (`CREATE_GLOBAL`, i.e. `kIOSurfaceIsGlobal`)
  or the task already holds it; otherwise `kIOReturnNotFound`;
- by Mach port: `create_port` gives the caller a send right to a receive right the service
  holds in its own F04 (`kernel/mach`) IPC space; `lookup_port` resolves any task's send
  right to that port.

Locks: `lock(options)` / `unlock(options)` with `kIOSurfaceLockReadOnly` (1) and
`kIOSurfaceLockAvoidSync` (2); other bits are `kIOReturnBadArgument`. Unlocking a lock the
task does not hold (or of the other kind) is `kIOReturnBadArgument`. Releasing a read-write
lock bumps the seed. While any task holds a read-only lock, the kernel write path
(`SEL_WRITE`) is refused with `kIOReturnNotPermitted` (0xe00002e2).

Pixel formats (`format.rs`): `BGRA`, `RGBA`, `l10r`, `RGhA`, `RGfA`, `L008`, `L016`,
`2C08` (single plane) and `420v`, `420f`, `x420` (bi-planar 4:2:0). Rows are aligned to 64
bytes, plane offsets to 64, the allocation rounded to 16 KiB pages.

```sh
frameworks/IOSurface/check.sh          # fmt, clippy -D warnings, host tests, vector, mutants, aarch64 build
frameworks/IOSurface/check.sh --qemu   # also boots the EL0 guest under QEMU TCG
```

## Layout

- `src/root.rs`: `Root`, the service (surfaces, per-task handles, locks, seeds, ports,
  teardown on release / task exit / no-senders).
- `src/client.rs`: the IOSurfaceRoot user-client selector table (`abi::SEL_*`, Tirol v0
  scalar wire, not Apple's private ABI).
- `src/format.rs`: layouts and per-plane properties.
- `tests/`: host tests on K02's real `Machine` with host RAM (common/ copied from
  `kernel/machvm/tests/common`), `vectors/v0.json` pinned transcript.
- `mutants.py`: 15 planted bugs, each must fail a test.
- `qemu/`: EL0 guest probe adapted from K02's (`kernel/machvm/qemu`).

## Tests

- Positive (ticket): A creates a surface, locks it, fills every byte at EL0, unlocks; the
  surface port goes to B in a real F04 message; B looks the surface up from the port, locks
  read-only and hashes every byte at EL0. Both hashes and the kernel's own hash agree, and
  both mappings resolve to the same frame (`tests/surface.rs::positive_…`,
  `vectors/v0.json`, `qemu/expect/pass.txt` line `HASH … identical=true same_frame=true`).
- Negative control (ticket): with B holding a read-only lock, A's write returns
  `kIOReturnNotPermitted` and the bytes are unchanged; after B unlocks the same write
  succeeds (`tests/surface.rs::negative_…`, guest line `NEGATIVE write_read_only_locked
  kr=0xe00002e2 unchanged=true`). `check.sh --qemu` also requires the guest run to be
  rejected against transcripts with that kr changed to 0 or with `identical=false`.
- Lookup rules, ports (non-surface ports rejected, no stray rights left in the service
  space), port pinning until no-senders, lock/seed rules, layouts of every format,
  properties per plane, bounds, tagging, full tables, teardown to zero entries/objects/frames.
- Unimplemented entry points return `kIOReturnUnsupported` and the guest prints
  `T0 UNSUPPORTED <launch> <what>`: `iosurface_set_purgeable`, `iosurface_set_value`,
  `iosurface_copy_value`, `iosurface_selector` (unknown selector), `iosurface_pixel_format`
  (format not in the table), `iosurface_planar_row_bytes` (explicit row bytes on a planar
  format). The guest run exercises `iosurface_set_purgeable`.

## Stubs (do not count as implemented)

- **K07 IOKit dispatch** (kernel/iokit is not on main): nothing routes
  `IOServiceOpen("IOSurfaceRoot")` / `IOConnectCallScalarMethod` to `client::call`. The
  guest uses `svc #0x5` (x0 = selector, x1..x6 scalars → x0 = IOReturn, x1..x4 outputs) as
  a stand-in; host tests call `client::call` directly.
- **EL0 mach_msg on K02 maps**: F04's `Ipc::trap` copies through A06 `AddressSpace`, not
  K02 maps, so the guest moves the surface port A → B with a kernel-side F04 send/receive
  (real port descriptor, COPY_SEND), not an EL0 `mach_msg`.
- **F04 no-senders notification** does not exist: `Root::no_senders` is the hook, called
  explicitly by tests and the guest after the last send right is gone.
- **Task exit**: `Root::task_exit` must be called before the task's map is destroyed; no
  task lifecycle owner calls it yet.
- **Reference profile**: no Mac capture (A09 pending). All expected values are Tirol's own.

## Facts and assumptions

From xnu `iokit/IOKit/IOReturn.h` (xnu-12377.121.6, hash in `PROVENANCE.json`): the IOReturn
values. From public Apple documentation: `kIOSurfaceLockReadOnly` = 1,
`kIOSurfaceLockAvoidSync` = 2, the CoreVideo pixel-format four-character codes, and
`VM_MEMORY_IOSURFACE` = 88 (already in K02's abi).

Unverified on a Mac (reference comparison pending):

- Row alignment 64, plane offset alignment 64, page-rounded allocation. Real IOSurface
  alignment depends on the GPU (`IOSurfaceAlignProperty`); CA/Metal must read back
  bytes-per-row, not assume it.
- Error codes for lookup failures (`NotFound` by id, `BadArgument` for a non-surface port)
  and for unlock mismatches (`BadArgument`).
- Surface-level width/height/bytes-per-row of a planar surface report plane 0.
- Seed bumps on each read-write unlock only.
- EL0 stores into a surface that another task holds read-only locked are not blocked (only
  the kernel write path checks); real IOSurface does not write-protect mappings either, but
  this is not observed.
- Non-global surfaces are invisible by id to other tasks (`kIOReturnNotFound`).
