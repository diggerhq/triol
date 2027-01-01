# tirol-virtio (F09)

VM storage and job I/O: one bounded virtio block transport, a read-only base and input
volume, a per-job writable scratch volume, and a host-mediated record protocol for job
output. No host filesystem is mounted into the guest and no credentials cross the boundary:
the host hands QEMU three raw disk images and reads the scratch image back after power-off.

```
host                                   guest (QEMU virt, aarch64, TCG)
twv.py stage base  vectors/base  --->  base.img     ro  virtio-blk  TWV1 kind=base
twv.py stage input vectors/input --->  input.img    ro  virtio-blk  TWV1 kind=input (holds `job`)
twv.py scratch 256 <nonce>       --->  scratch.img  rw  virtio-blk  TWV1 kind=scratch, nonce in id
twv.py extract scratch.img <nonce> <--- TREC records written by job.rs, END or FULL terminator
```

## Design

- `src/blk.rs`: virtio-mmio v2 (modern only) block driver. Rejects legacy v1 transports,
  non-block devices and devices without VERSION_1. Accepts only VERSION_1, RO and FLUSH,
  checks FEATURES_OK. One split virtqueue of 4 descriptors, one request in flight
  (header, data, status), at most 4096 bytes per request, polled with a bound. Reads land in
  a bounce buffer poisoned before every request and are copied out only on success, so a
  short or failed read never returns stale bytes.
- Error model: the status byte is checked first; IOERR and UNSUPP leave the device usable.
  A timeout, DEVICE_NEEDS_RESET, a short or overlong used length, or an unknown status marks
  the driver broken: every call returns `NeedsRecover` until `recover()` does a full device
  reset and re-initialisation. Range and read-only checks happen before anything is posted.
- `src/volume.rs`: TWV1 volume format. 512-byte header (magic, version, kind, 16-byte id,
  sectors, entry count, payload SHA-256, header SHA-256), 64-byte directory entries with
  names `[a-z0-9._-]{1,39}` except `.` and `..`, strictly ascending, contiguous and
  sector-aligned. `open` checks every field and, with `verify`, the payload digest; a
  device smaller than the header claims is `Truncated`.
- `src/job.rs`: TREC output records (96-byte header: magic, seq, kind, lengths, run nonce,
  SHA-256 over nonce, seq, kind, name and data; sector padded). The writer refuses a
  scratch whose first record sector is not zero (`StaleScratch`), always keeps one sector
  for the terminator, and on disk-full writes a FULL record instead of a partial file.
  Flushes before and after the terminator. `Job::run` interprets the input's `job` script
  (`log`, `hash`, `copy`, `upper`, `fill`, `reset`, `probe-short`, `probe-base-write`,
  `crash`, `exit`).
- `src/sha256.rs`: FIPS 180-4 SHA-256, no crates.
- `tools/twv.py`: an independent host implementation of staging and extraction. Staging is
  deterministic (sorted names, no mtimes, refuses symlinks and non-regular files).
  Extraction rejects a foreign nonce (stale), bad digests, sequence gaps, non-zero padding,
  bytes after the terminator, bad names and a missing terminator. Verdicts come from the
  image bytes, not from guest serial lines.
- `src/guest.rs`, `src/entry.S`, `link.ld`: bare-metal harness at 0x40200000 with the MMU
  off. It scans the 32 virtio-mmio windows at 0x0a000000, runs the job and powers off with
  PSCI SYSTEM_OFF.

## Commands

```
drivers/virtio/check.sh            # fmt, clippy (host and guest), 21 host tests,
                                   # trust-length negative, twv mutation tests, guest builds, W+X
drivers/virtio/check.sh --qemu     # plus 11 QEMU cases and the no-full-reserve negative
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, rustfmt, clippy, binutils
`readelf`, python3 and `qemu-system-aarch64`. QEMU runs `-M virt-8.2 -cpu cortex-a72 -accel
tcg -nodefaults -nic none -monitor none -global virtio-mmio.force-legacy=false` with raw
`if=none` drives only; `check.py` refuses any argv naming virtfs, 9p, vhost-user,
virtiofs, netdev and similar.

## Evidence (`--qemu`)

| Case | Shows |
|---|---|
| staged-input-reproducible | two stagings from differently ordered copies are byte-identical and match `vectors/expected.json` |
| job-a | full job: END status=0, 10 records, one reset recovered; extracted files match host-computed bytes; base and input images unchanged |
| teardown-a | scratch image deleted after extraction |
| job-b-independent-scratch | fresh scratch with a new nonce: only job B's file, no byte of A's output or nonce |
| disk-full | 16-sector scratch: FULL terminator, 2 complete records, refused byte count reported, host extraction succeeds |
| neg-stale-reuse | reusing A's scratch: guest refuses (`StaleScratch`), host extraction with B's nonce says stale |
| neg-crash-no-terminator | job crashes mid-run: host extraction refuses, no terminator |
| neg-writable-base | base attached writable: guest refuses the roles |
| neg-legacy-transport | default QEMU legacy transport: all three devices `Version(1)` |
| neg-truncated-input | input image cut by one sector: `Truncated` and the job does not run |
| argv-guard | host-filesystem and network options are refused before QEMU starts |

Negative controls in `check.sh`: building with `trust-length` (ignore short used lengths)
must fail `short_io_requires_recovery`; building with `no-full-reserve` (no terminator
sector) must fail the `disk-full` QEMU case. `evidence/` holds the serial transcripts,
`results.json`, `readelf.txt` and the negative-control logs from a debian:trixie-slim run
with the Actions install steps.

## Stubs

- F01 (`kernel/vfs`, PR #32) is not merged. The work volume is exposed at block level
  (`BlockIo`, `volume::open`, `Volume::read_at`, `job::Writer`) only; mounting it through
  the VFS is a child job once F01 lands.
- The harness runs with the MMU off (VA = PA). B01 (`kernel/mmu`) integration, mapping the
  MMIO windows device-nGnRE and the DMA area non-cacheable or with cache maintenance, is a
  child job.

## Unknowns and limits

- "Reset" is a driver-initiated virtio device reset in the middle of a write
  (`reset_during_write`), not a QEMU `system_reset`. A guest reboot mid-job is covered only
  as a crash without terminator.
- Polled, single vCPU, one request in flight, no interrupts, no indirect descriptors, no
  event index. 4096 bytes per request.
- Short I/O is exercised by the fake device in host tests; QEMU does not produce short used
  lengths on demand. Past-end I/O under QEMU returns IOERR and the device stays usable.
- Disk-full is space exhaustion in the scratch image, not host ENOSPC.
