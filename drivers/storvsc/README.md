# drivers/storvsc (AZ06)

Hyper-V storage VSC: SCSI over VMBus for the Azure OS disk, exposed as a `BlockDevice`
(block size, block count, read, write, flush) for F01's VFS. Clean-room from public Hyper-V,
T10 SCSI, UEFI and FAT32 documents; see `PROVENANCE.json`.

## Layout

- `src/storvsc.rs` — VSTOR handshake (BEGIN_INIT, version negotiation 0x0602 → 0x0600 → 0x0501,
  QUERY_PROPERTIES, END_INIT), TEST UNIT READY with unit-attention retry, READ CAPACITY(10)/(16),
  READ(16)/WRITE(16) through a bounce buffer sent as GPA-direct packets, SYNCHRONIZE CACHE.
- `src/proto.rs`, `src/scsi.rs` — packet layout, CDBs, sense parsing.
- `src/gpt.rs`, `src/fat.rs`, `src/sha256.rs` — GPT (CRCs checked), read-only FAT32, SHA-256:
  enough to read `\TIROL\KERNEL.ELF` from the ESP and hash it (`hash_esp_file`).
- `src/guest.rs` — bare-metal aarch64 harness for QEMU `virt`.
- `src/vmbus.rs` — `Transport` over AZ05's `tirol-vmbus` channel.
- `tests/model/` — independent storvsp host model with fault injection; `tests/host.rs` — 27 tests.
- `tools/mkdisk.sh` — builds the 80 MiB GPT + FAT32 test disk (AZ08 layout) and `disk.json`.

## Error model

Every completion is checked before data is used: request id must match the outstanding request
(strays are dropped and counted, never accepted), VSTOR status, SRB status, SCSI status and sense,
and `transfer_len` must equal the requested length (`ShortTransfer`, not data). Reads go into a
bounce buffer pre-filled with 0xa5, so an unfilled buffer is never mistaken for data. Range is
checked before anything is sent. REMOVE_DEVICE → `Removed`. Unimplemented entry points
(`discard`, `open_subchannels`) return `Unsupported` and the harness prints `T0 UNSUPPORTED`.

## Commands

```
drivers/storvsc/check.sh            # from repo root; exits non-zero on failure
```

Runs fmt, clippy (host and guest), builds the disk, 27 host tests, two negative-control builds
(`--features no-id-check`, `--features no-length-check`) that must fail exactly their tests,
the guest build with a W+X check, then QEMU: positive transcript vs `vectors/qemu-positive.expected`
and digest vs `disk.json`, a broken GPT header that must be refused, and a changed kernel byte
whose digest must differ. Needs rustup 1.90.0 (aarch64-unknown-none-softfloat, clippy, rustfmt),
gdisk, dosfstools, mtools, qemu-system-aarch64 ≥ 8.2, python3.

## Stubs

- **AZ05 transport (resolved).** `src/vmbus.rs` implements `Transport` over `tirol-vmbus`
  (`send`, `send_gpa_direct`, `recv`; path dependency `../vmbus`). It builds only once AZ05
  (PR #89) is on main. The adapter is not run here: the storvsc tests use the storvsp model, and
  tirol-vmbus's host model is private to its tests.
- **Channel discovery (AZ05/AZ03).** The storage channel offer and ring GPAs come from VMBus; not wired.
- **QEMU stands in for VMBus.** The guest harness reads the same disk format through F09 virtio-blk
  to prove GPT/FAT32/SHA-256 on target; the storvsc path itself runs only against the host model.
- **OS disk address 0:0:0, version choice, ENUMERATE_BUS** (counted, not parsed): `CONFIRM` on Azure.
- **Azure boot.** The real-VM positive (read GPT and a known file, digest matches the build) is
  not run; it waits for the coordinator's spend rules.

## Status

Host model and QEMU checks pass. Not yet run on Hyper-V/Azure.
