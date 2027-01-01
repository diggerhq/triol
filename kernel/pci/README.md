# kernel/pci — PCIe host bridge from ACPI (EC01)

Finds the PCIe root complex from the ACPI MCFG and the host bridge's `_CRS`
in the DSDT/SSDTs, walks ECAM config space, sizes and assigns every BAR and
bridge window, and reports each function's MSI-X table. Built for EC2
Graviton (MCFG + ECAM + GICv3 ITS); developed on QEMU virt with ACPI.

## Interface (for EC02 NVMe, EC03 ENA)

```rust
use tirol_pci::{aml, enumerate, host_bridge, msix, Config, Mcfg, Topology};

let mcfg = Mcfg::parse(mcfg_bytes, mcfg_addr, &ram)?;      // MCFG_* errors
let host = host_bridge(&mcfg.entries[0], &found, &bodies, &ram)?; // CRS_* errors
let mut topo = Topology::new(host);
enumerate(&mut ecam, &mut topo)?;                          // BAR_NO_FIT, ...
let nvme = topo.iter().find(|f| f.class >> 8 == 0x0108).unwrap();
let bar0 = nvme.bar(0).unwrap();        // kind, size, bus address
let mmio = topo.cpu(bar0);              // CPU physical address
let t = msix::table(&topo, nvme).unwrap(); // table/PBA CPU addresses, vectors
msix::enable(&mut ecam, nvme);          // bus master + MSI-X on, INTx off
```

`Config` is the config-space accessor (`read32`/`write32` by `Bdf` and
offset); the guest implements it over ECAM. Every refusal is an `Error` with
a `Kind` whose `name()` is the serial record name.

## Records

```
TIROL PCI MCFG seg=0 ecam=0x4010000000 bus=0-255
TIROL PCI HOST _SB_.PCI0 pcie=1 seg=0 uid=0 bus=0-255 mem32=... mem64=... io=...
TIROL PCI FN 01:00.0 1b36:0010 class=010802 rev=2 hdr=0 pcie_type=0 pin=1
TIROL PCI BAR 01:00.0 0 mem64 size=0x4000 addr=0x10000000
TIROL PCI BRIDGE 00:01.0 bus=1-1 pref64=1 io=- mem=0x10000000-0x100fffff pref=-
TIROL PCI MSIX 01:00.0 vectors=9 table=bar0+0x2000 pba=bar0+0x3000
TIROL PCI SUMMARY functions=5 buses=0-2
TIROL PCI FAIL BAR_NO_FIT 01:00.0 bar=0 size=0x4000 window=0x10000000-0x10000fff of=00:01.0
TIROL PCI NONE reason=NO_MCFG
```

A platform with no MCFG (Azure Arm64, where PCI arrives over VMBus) is a
clean `TIROL PCI NONE` and the boot goes on.

## Checks

`kernel/pci/check.sh` (from anywhere): fmt, host tests (a config-space model
of the QEMU topology, the captured QEMU DSDT, MCFG/`_CRS`/capability faults),
guest build, then the QEMU cases in `check.py`:

- **boot** (positive): two root ports, NVMe, virtio-net-pci. Every function,
  BAR address and size, bridge bus range and window must equal QEMU's own
  `query-pci` after the guest programmed the bus; MSI-X counts must equal the
  device properties (nvme `msix_qsize=9`, virtio `vectors=3`, root ports 1).
- **mcfg-over-ram**: MCFG base moved onto RAM → `MCFG_OVERLAPS_RAM`.
- **bar-no-fit**: PCI0 `_CRS` 32-bit window cut to 4 KiB → `BAR_NO_FIT`
  naming the BAR, the window and the bridge that owns it.
- **mcfg-bus-range**: MCFG buses 0-15 under a `_CRS` of 0-255 → `CRS_BUS_RANGE`.
- **no-mcfg**: MCFG renamed → `TIROL PCI NONE`, then `T0 BOOT 14`.

`--host` skips QEMU. Evidence lands in `build/ec01-evidence`; a copy of one
run is in `evidence/`.

## Stubs

- **AZ03 (kernel/acpi) parsed tables**: `src/tables.rs` is a minimal
  RSDP → XSDT → FADT walk to the MCFG, DSDT, SSDTs and MADT. Replace with
  `tirol_acpi::tables()` when AZ03 merges.
- **AZ02 firmware hand-off**: the guest runs QEMU's fw_cfg table-loader
  itself (`src/guest/loader.rs`, copied from AZ03) to get the RSDP, and sizes
  RAM by probing instead of reading the UEFI memory map.
- **Console**: the virt board's fixed PL011, not the SPCR UART.

## Not yet

- MSI-X through the GICv3 ITS (MADT ITS entry, device/collection tables,
  LPI delivery) and the legacy INTx fallback: the API reports vector counts
  and table addresses and can enable MSI-X, but no vector is routed yet.
