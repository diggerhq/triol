# kernel/pci — PCIe host bridge from ACPI (EC01)

Finds the PCIe root complex from the ACPI MCFG and the host bridge's `_CRS`
in the DSDT/SSDTs, walks ECAM config space, sizes and assigns every BAR and
bridge window, and routes interrupts: MSI-X vectors to LPIs through the
GICv3 ITS (MADT + IORT), or legacy INTx to SPIs (`_PRT` + link `_CRS`) when
there is no ITS. Built for EC2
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

// Interrupt routing helpers (the guest's src/guest/irq.rs does the MMIO):
let g = gic::madt(madt, madt_addr)?;               // GICD, GICR, ITS bases
let t = gic::iort_map(iort, iort_addr, seg, nvme.bdf.rid())?; // ITS, DeviceID
let (slot, pin) = irq::intx_root(&topo, nvme).unwrap(); // after swizzling
let src = aml::prt_lookup(body, prt, slot, pin);   // GSI or link device
```

After EC01's boot step every MSI-X table entry holds its ITS doorbell
(`GITS_TRANSLATER`) and EventID = vector number, **masked**; LPIs are
consecutive per function from 8192 in enumeration order (`TIROL PCI MSI`
gives the range). A driver unmasks the entries it uses (vector control
dword = 0) and calls `msix::enable`.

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
TIROL PCI IRQ GIC gicd=0x8000000 gicr=0x80a0000 its=1 iort=1 mode=its
TIROL PCI MSI 01:00.0 its=0 devid=0x100 vectors=9 lpi=8193-8201 doorbell=0x8090040
TIROL PCI IRQ DELIVERED 01:00.0 msix vector=0 intid=8193 identify_vid=0x1b36
TIROL PCI INTX 01:00.0 pin=A root_slot=1 root_pin=A gsi=36 link=L001
TIROL PCI IRQ DELIVERED 01:00.0 intx pin=A intid=36 identify_vid=0x1b36
```

A platform with no MCFG (Azure Arm64, where PCI arrives over VMBus) is a
clean `TIROL PCI NONE` and the boot goes on; a GIC with no ITS (Azure
Arm64's GICv2m-only case) or no IORT is INTx-only, not a panic.

Delivery is proven, not assumed: the NVMe controller runs an admin Identify
and its completion must be acknowledged at `ICC_IAR1_EL1` as exactly the LPI
(or SPI) routed for it, with PSTATE.I masked so the CPU only polls.

## Checks

`kernel/pci/check.sh` (from anywhere): fmt, host tests (a config-space model
of the QEMU topology, the captured QEMU DSDT, MCFG/`_CRS`/capability faults),
guest build, then the QEMU cases in `check.py`:

- **boot** (positive): two root ports, NVMe, virtio-net-pci. Every function,
  BAR address and size, bridge bus range and window must equal QEMU's own
  `query-pci` after the guest programmed the bus; MSI-X counts must equal the
  device properties (nvme `msix_qsize=9`, virtio `vectors=3`, root ports 1).
  Every MSI-X function must be mapped with DeviceID = RID (QEMU's IORT is an
  identity map) on disjoint LPI ranges of its vector count, and the NVMe's
  Identify completion must arrive as its first LPI.
- **mcfg-over-ram**: MCFG base moved onto RAM → `MCFG_OVERLAPS_RAM`.
- **bar-no-fit**: PCI0 `_CRS` 32-bit window cut to 4 KiB → `BAR_NO_FIT`
  naming the BAR, the window and the bridge that owns it.
- **mcfg-bus-range**: MCFG buses 0-15 under a `_CRS` of 0-255 → `CRS_BUS_RANGE`.
- **no-mcfg**: MCFG renamed → `TIROL PCI NONE`, then `T0 BOOT 14`.
- **no-its**: MADT ITS entry retyped → INTx mode; the NVMe's completion must
  arrive on the SPI QEMU wires to its root-port slot (35 + slot % 4).
- **iort-no-mapping**: IORT input bases moved past every RID → `IORT_NO_MAPPING`.
- **iort-wrong-devid**: IORT output bases off by one → the ITS drops the
  MSI and the delivery test fails as `LPI_NOT_DELIVERED` (the grader's proof
  that the positive delivery check can fail).

`--host` skips QEMU. Evidence lands in `build/ec01-evidence`; a copy of one
run is in `evidence/`.

## Stubs

The RSDP → XSDT → FADT walk and every table checksum are AZ03's
(`tirol_acpi::tables`, kernel/acpi); `src/tables.rs` only picks out the MCFG,
DSDT, SSDTs, MADT and IORT, and its refusals keep AZ03's names.

- **Scratch memory**: ITS/LPI tables and the NVMe test queues sit at fixed
  RAM addresses (0x44000000-0x44063000, `src/guest/irq.rs`) until a page
  allocator exists.
- **One CPU**: collection 0 targets the boot CPU's redistributor only.
- **AZ02 firmware hand-off**: the guest boots with `-kernel` and runs QEMU's
  fw_cfg table-loader itself (`src/guest/loader.rs`) to get the RSDP, and
  sizes RAM by probing instead of reading the UEFI memory map, so that it,
  not AAVMF, assigns the BARs.
- **Console**: the virt board's fixed PL011, not the SPCR UART.
