# drivers/nvme — EC02 NVMe boot disk

An NVMe driver for the EC2 boot disk, developed on QEMU `-device nvme` (virt-8.2), with a
read-only GPT + FAT32 reader for the EFI system partition and an import of files into F01's
VFS (`kernel/vfs`).

```
drivers/nvme/check.sh              # host checks, then the QEMU cases (default)
drivers/nvme/check.sh --no-qemu    # host checks only
```

## Layout

| Path | What |
|---|---|
| `src/nvme.rs` | Controller reset, admin queue, Identify (controller, namespace 1), one I/O queue pair, Read/Write/Flush with PRP1 through a 4 KiB bounce page, MSI-X completion, recovery |
| `src/regs.rs` | Register offsets and the `Regs` trait (MMIO on the guest, a model controller in the tests) |
| `src/gpt.rs` | Protective MBR, GPT header and entry-array CRC32, range checks, `PartDev` partition view |
| `src/fat.rs` | FAT32 mount, 8.3 path lookup, cluster chains checked against the file size before any byte is delivered |
| `src/vfs_import.rs` | Copies a FAT file into `tirol-vfs` (create-exclusive, mode 0444) after checking size and chain |
| `src/pci_stub.rs` | **Stub of EC01's PCIe API**: ECAM scan, BAR0 assignment, MSI-X table programming |
| `src/guest.rs` | QEMU harness: prints `EC02 ...` lines graded by `check.py` |
| `tools/mkdisk.py` | Deterministic 48 MiB GPT disk: 40 MiB FAT32 ESP with `/TIROL/{KERNEL.ELF,HELLO.TXT,MANIFEST.TXT}` and a 1 MiB scratch partition; fault images |
| `tests/host.rs` | Model NVMe controller and the driver, GPT, FAT and VFS tests |

## Completion checks

Every completion must carry the current phase bit, the submitted command id and the
submitting queue id. Otherwise the driver returns `StalePhase`, `BadCompletion` or
`Timeout`/`NoInterrupt`, marks the queues broken (`NeedsRecover`) until `recover()` resets the
controller, and never copies the bounce page to the caller. A read outside the namespace is
refused before submission (`Range`); the controller's own refusal (`Status { sct: 0, sc: 0x80 }`)
also leaves the buffer untouched. A short FAT chain is `ShortChain` with no bytes delivered.

Negative control: a temporary host-only copy of the driver accepts any entry whose command id matches and
skips the id checks; `check.sh` requires the wrong-id, wrong-queue and stale-phase tests to
fail under it.

## QEMU cases (`check.py`)

`good` (kernel and hello digests equal the build's sha256, VFS read-back, scratch write
verified in the host image with every other byte unchanged, range probes, every command
completed through MSI-X, `fsck.fat -n` clean), `reproducible`, `gpt-crc`, `truncate`,
`short-chain`, `corrupt-data`.

## Stubs and limits

- **EC01 PCIe** is stubbed in `src/pci_stub.rs` (bus 0 ECAM scan at QEMU's `highmem=off`
  address, BAR0 from the 32-bit window, MSI-X table in BIR 0). No ACPI MCFG, bridges or
  resource allocator. Replace with `kernel/pci` when EC01 lands.
- **MSI-X targets a RAM mailbox** in the DMA area instead of the GICv3 ITS, until EC01 routes
  interrupts; the driver waits for the message, then checks the completion entry.
- Waits are bounded by the ARM generic timer (10 s) in the guest and by a spin count in tests.
- VFS **import**, not a mount: F01 is in-memory with a 32 KiB per-file limit.
- FAT32 8.3 names only, read-only; 512 or 4096-byte blocks; one command in flight; 4 KiB per command.
- MMU off (identity, device memory) as in `drivers/virtio`; no cache maintenance yet.
- Not run on EC2 (no AWS access from this thread): the Graviton/Nitro half of the positive
  control is pending.
