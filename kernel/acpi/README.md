# Tirol ACPI discovery (AZ03)

A `no_std` Rust crate that finds the platform from ACPI tables instead of a device tree: RSDP and XSDT, the MADT (GICv3 distributor, redistributors, ITS, CPUs), the GTDT (generic timer interrupts), the SPCR (serial console) and a structural walk of the DSDT and SSDTs that lists devices and looks for VMBus (`_HID`/`_CID` `VMBUS` or `VMBus`). Every refusal has a name; nothing in it loops on table data.

The same crate builds three ways:

- a bare-metal guest (`src/main.rs`) for QEMU virt that erases the device tree, discovers the platform from ACPI, probes what it found, moves its console to the SPCR UART and prints `T0 BOOT 14`;
- a host reader (`examples/report.rs`) that prints the same report from an `acpidump` text capture, for the Azure tables;
- host tests (`cargo test --lib`).

## Run

```sh
kernel/acpi/check.sh           # fmt, host tests, grader tests, host report, guest build
kernel/acpi/check.sh --qemu    # plus the six QEMU guest cases
```

By hand, from this directory:

```sh
cargo build --locked --target aarch64-unknown-none-softfloat
qemu-system-aarch64 -machine virt-8.2,gic-version=3,virtualization=off,secure=off \
  -cpu max -accel tcg -m 512M -smp 1 -display none -monitor none -serial stdio \
  -nic none -no-reboot -kernel target/aarch64-unknown-none-softfloat/debug/tirol-acpi
cargo run --features std --example report -- vectors/qemu-virt-8.2.acpidump.txt
```

The host reader takes `acpidump` output from a Linux guest (`sudo acpidump > tables.txt`) as is.

## Serial records

```
TIROL DTB erased 0x40000000-0x40200000
TIROL FIRMWARE fwcfg blobs=2 window=0x42000000-0x42020040 write_pointer_skipped=0
TIROL ACPI RSDP 0x42000000 rev=2 oem=BOCHS_ xsdt=0x420018ee
TIROL ACPI TABLE <SIG> <addr> len=<n> rev=<r>                 one per table
TIROL ACPI GIC v=3 gicd=0x8000000 gicr=0x80a0000 gicr_len=0xf60000 gicr_ranges=1 its=1 cpus=1
TIROL ACPI TIMER el1_phys=30 el1_virt=27 el2_phys=26 platform=0
TIROL ACPI SPCR type=pl011 base=0x9000000 access=3 gsiv=33 baud=3
TIROL ACPI DEVICE <path> hid=<id> cid=<id>                     one per device
TIROL ACPI NAMESPACE devices=45 dropped=0 partial=0 unknown=0x0
TIROL ACPI VMBUS absent | TIROL ACPI VMBUS <path> hid=... cid=...
TIROL ACPI USE uart=0x9000000 gicd_pidr2=0x3b gicr_pidr2=0x3b gicr_aff=0x0 mpidr_aff=0x0 cntfrq=62500000 counter_moves=1
T0 BOOT 14
```

A refusal prints `TIROL ACPI FAIL <NAME> <SIG> 0x<addr>` and then `T0 PANIC acpi <NAME>`, and the guest parks. Names: `RSDP_UNMAPPED RSDP_SIGNATURE RSDP_CHECKSUM RSDP_REVISION RSDP_EXT_CHECKSUM TABLE_UNMAPPED TABLE_LENGTH ACPI_CHECKSUM XSDT_SIGNATURE TOO_MANY_TABLES DUPLICATE_TABLE MISSING_TABLE MADT_ENTRY GIC_VERSION NO_GICD NO_GICR NO_CPU GTDT_LENGTH SPCR_LENGTH SPCR_INTERFACE SPCR_ADDRESS_SPACE SPCR_ADDRESS SPCR_UNMAPPED SPCR_NOT_UART GICD_UNMAPPED GICD_NOT_V3 GICR_UNMAPPED GICR_NOT_V3`.

`*_UNMAPPED` for a device address comes from a guarded read: a data abort on the probe instruction is turned into the named error instead of a hang.

## Cases (check.py)

A 16-byte page at 0x41000000 (`ACPIMODE<m>`, loaded with QEMU's generic loader) selects a fault to inject after the tables are built:

| case | mode | expected |
|---|---|---|
| boot | `n` | facts equal QEMU's own DTB for the same machine, `T0 BOOT 14` last |
| dump | `d` | the tables, as an `acpidump` file the host reader reports identically; iasl's device count (if installed) equals the walk's |
| madt-checksum | `c` | `ACPI_CHECKSUM APIC`, no BOOT |
| spcr-unmapped | `u` | `SPCR_UNMAPPED SPCR 0x9040000`, no BOOT |
| gicd-unmapped | `g` | `GICD_UNMAPPED APIC 0x9040000`, no BOOT |
| rsdp-checksum | `r` | `RSDP_CHECKSUM`, no BOOT |

The reference DTB is dumped by QEMU on the host (`-machine ...,dumpdtb=`); the guest never reads it.

## Stubs

- **RSDP hand-off.** AZ02's UEFI stub will pass the RSDP address (from the EFI configuration table) and the RAM map in boot-info. Until then the guest plays firmware itself: it runs QEMU's fw_cfg table-loader script (the same one AAVMF's QEMU ACPI driver runs), takes the RSDP from it, and uses the fixed span 0x40000000–0x44000000 as RAM. Marked `STUB` in `src/main.rs`.
- **Early console.** Before the SPCR is parsed, failures print on the fixed virt PL011 at 0x09000000.
- **Azure tables.** Not yet run: they come from AZ01 as `acpidump` captures. The host reader and `vectors/` are ready for them.
