# tirol-memory (A06)

Bounded, allocation-free model of user memory ownership for Tirol. `no_std`, `forbid(unsafe_code)`, no dependencies. It never touches page tables: it tells a hardware adapter what to do, in order.

```sh
kernel/memory/check.sh     # fmt, clippy -D warnings, host tests, vector, aarch64-unknown-none-softfloat build
```

Toolchain: the repository's `rust-toolchain.toml` (1.90.0, target `aarch64-unknown-none-softfloat`, plus `clippy`).

## What it provides

- `Granule`: 4, 16 or 64 KiB (`shift` 12, 14, 16), default 16 KiB. Other shifts are `Unsupported`. A 4 KiB run is a separate profile and cannot satisfy the 16 KiB gate.
- `FrameAllocator<N>`: one contiguous RAM range of at most `N` frames. Reserved spans are half-open, rounded outward to whole frames and clipped to RAM (device ranges outside RAM are ignored). Each frame is `Free`, `Reserved` or `Owned(asid)`; only the owner can free it. Lowest free frame first, so traces are deterministic. ASIDs 1..=255 are handed out once at a time (0 is the kernel).
- `SliceMemory`: host-backed physical memory adapter over a borrowed byte slice at a base address. The kernel will need its own adapter over its linear map.
- `AddressSpace<P>`: at most `P` page or guard entries inside a half-open user window `[lo, hi)`, `lo` ≥ one page.
  - `map_zeroed(va, len, perm, max)`: fresh zeroed frames. All-or-nothing: a failure at any allocation or zero-fill returns every frame and emits no action.
  - `map_guard`: records never-backed pages; mapping or copying into them fails.
  - `protect`: every page must be mapped and allow `perm` under its `max`; otherwise nothing changes.
  - `unmap`: no holes; invalidation and a barrier come before any frame is released.
  - `destroy(self)`: consumes the space, invalidates the ASID, releases every frame and the ASID.
  - `copy_in` (needs R) and `copy_out` (needs W) check every byte before copying any.
  - `kernel_write`: privileged initialization (segment loading); needs a mapping, not user permission.
  - `probe(va, access)` → `Mapped`, `Denied`, `Guard`, `Unmapped` for fault classification; `translate(va)`.
- `Perm`: R, W, X bits. W+X is `Protection`; W or X without R is `Unsupported`. `max` follows the A05 SegmentPlan's maximum protection.
- `Error`: `Range`, `Protection`, `OutOfMemory`, `Unsupported` (the four the v0 contract names).

## Hardware actions

The adapter receives `Action`s through `HwSink` and must apply them in order:

| Operation | Order |
|---|---|
| map | `Map`… then `Barrier` (entries were invalid, nothing to invalidate) |
| protect | `SyncInstructions` for pages becoming executable, `Protect`…, `InvalidateVa`…, `Barrier`; nothing for a no-op |
| kernel_write | `SyncInstructions` for executable pages written, `Barrier` |
| unmap | `Unmap`…, `InvalidateVa`…, `Barrier`, then `FrameReleased`… |
| destroy | `Unmap`…, `InvalidateAsid`, `Barrier`, then `FrameReleased`… |

`FrameReleased` is never emitted before the invalidation that covers the frame, so a frame is not reused while a stale translation can reach it.

## Tests and vector

- `tests/memory.rs`: reserved spans, wraparound, full-page and two-page boundaries, rollback at each allocation and each zero-fill, capacity, zero-fill on reuse across spaces, guard below a one-page stack (A04 probe at SP − 2 pages), alias protection (exclusive frames, unique ASIDs, no double map, W^X, max protection), action order, zero leaked frames after destruction, granule mismatch, 4 KiB profile.
- `tests/vector.rs` replays a launch-shaped scenario and compares its JSON trace with `vectors/v0.json` (v=0, lower-case hex). It never rewrites the file unless `TIROL_WRITE_VECTOR=1` is set; review the diff if you do.
- `mutants.py` plants ten bugs one at a time (no rollback, no zero-fill, release before invalidation, copy before check, W+X, reserved span not rounded, non-owner free, destroy leak, wrapping end, guard mappable) and fails if any survives the tests.
- Test doubles (recording sink, failing frame source, failing zero-fill) live only in `tests/common`.

## Limits

- Linear scans over fixed tables; fine for the first gate's handful of pages.
- One RAM range per allocator. Multiple ranges from BootInfo need one allocator each or a later extension.
- No real page tables, TLB instructions or cache maintenance here: B01 implements `HwSink` and `PhysMem` for the guest.
- No concurrency: every mutation takes `&mut`, and the first gate has one vCPU. SMP would need a lock around the allocator and a TLB shootdown protocol.
- Dropping an `AddressSpace` without `destroy` leaves its frames owned; `live_frames` reports it.

## Provenance

Original code written for this ticket (generated with Claude, reviewed by the ticket worker). No external source imported. Design facts: AArch64 translation granules and the need for TLB invalidation before frame reuse and instruction-cache maintenance before executing written code, from the Arm Architecture Reference Manual (public), as summarized in `docs/kernel.md`.
