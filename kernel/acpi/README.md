# Tirol ACPI discovery (AZ03)

A `no_std` Rust crate that finds the platform from ACPI tables instead of a device tree: RSDP and XSDT, the MADT (GICv3 distributor, redistributors, ITS, CPUs), the GTDT (generic timer interrupts), the SPCR (serial console) and a structural walk of the DSDT and SSDTs that lists devices and looks for VMBus (`_HID`/`_CID` `VMBUS` or `VMBus`). Every refusal has a name; nothing in it loops on table data.

The same crate builds three ways:

- a bare-metal guest (`src/main.rs`) that AZ02's UEFI stub enters with its boot-info block (`TIROLUEF`, `kernel/uefi/README.md`); it takes the RSDP and memory map from the block, discovers the platform from ACPI with no device tree, probes what it found, moves its console to the SPCR UART and prints `T0 BOOT 14` and `T0 END`;
- a host reader (`examples/report.rs`) that prints the same report from an `acpidump` text capture, for the Azure tables;
- host tests (`cargo test --lib`).

## Run

```sh
kernel/acpi/check.sh           # fmt, host tests, grader tests, host report, guest build
kernel/acpi/check.sh --qemu    # plus the six QEMU guest cases (AAVMF + AZ02 stub, ~40 s)
```

`--qemu` needs the `aarch64-unknown-uefi` target, `mtools` and AAVMF (`qemu-efi-aarch64`, or QEMU's own `share/qemu/edk2-aarch64-code.fd`, or `AAVMF_CODE=`). Each case builds a FAT ESP with the stub as `\EFI\BOOT\BOOTAA64.EFI` and the guest as `\TIROL\KERNEL.ELF` and boots it through the reference T0 runner (`qa/runner/t0.py`).

Host reader, from this directory:

```sh
cargo run --features std --example report -- vectors/qemu-virt-8.2.acpidump.txt
```

The host reader takes `acpidump` output from a Linux guest (`sudo acpidump > tables.txt`) as is.

## Serial records

```
TIROL UEFI STUB ...                                             AZ02's stub, before ExitBootServices
TIROL ACPI HANDOFF block=0x5cb40000 rsdp=0x5cb43018 dtb=0x0 descriptors=35 ram_spans=1 ram_kib=524288
TIROL ACPI RSDP 0x5cb43018 rev=2 oem=BOCHS_ xsdt=0x5cb43f18
TIROL ACPI TABLE <SIG> <addr> len=<n> rev=<r>                 one per table
TIROL ACPI GIC v=3 gicd=0x8000000 gicr=0x80a0000 gicr_len=0xf60000 gicr_ranges=1 its=1 cpus=1
TIROL ACPI TIMER el1_phys=30 el1_virt=27 el2_phys=26 platform=0
TIROL ACPI SPCR type=pl011 base=0x9000000 access=3 gsiv=33 baud=3
TIROL ACPI DEVICE <path> hid=<id> cid=<id>                     one per device
TIROL ACPI NAMESPACE devices=46 dropped=0 partial=0 unknown=0x0
TIROL ACPI VMBUS absent | TIROL ACPI VMBUS <path> hid=... cid=...
TIROL ACPI USE uart=0x9000000 gicd_pidr2=0x3b gicr_pidr2=0x3b gicr_aff=0x0 mpidr_aff=0x0 cntfrq=62500000 counter_moves=1
T0 BOOT 14
T0 END
```

The parser reads only memory the UEFI map types as ACPI reclaim, ACPI NVS or runtime data; device windows the tables name must lie outside the map's RAM. The block's DTB pointer is never dereferenced, and in this profile it is 0 (AAVMF in ACPI mode). A bad block prints `T0 PANIC uefi <reason>` (AZ02's names).

A refusal prints `TIROL ACPI FAIL <NAME> <SIG> 0x<addr>` and then `T0 PANIC acpi <NAME>`, and the guest powers off (PSCI). Names: `RSDP_UNMAPPED RSDP_SIGNATURE RSDP_CHECKSUM RSDP_REVISION RSDP_EXT_CHECKSUM TABLE_UNMAPPED TABLE_LENGTH ACPI_CHECKSUM XSDT_SIGNATURE TOO_MANY_TABLES DUPLICATE_TABLE MISSING_TABLE MADT_ENTRY GIC_VERSION NO_GICD NO_GICR NO_CPU GTDT_LENGTH SPCR_LENGTH SPCR_INTERFACE SPCR_ADDRESS_SPACE SPCR_ADDRESS SPCR_UNMAPPED SPCR_NOT_UART GICD_UNMAPPED GICD_NOT_V3 GICR_UNMAPPED GICR_NOT_V3`.

`*_UNMAPPED` for a device address comes from a guarded read: a data abort on the probe instruction is turned into the named error instead of a hang.

## Cases (check.py)

The guest carries a 16-byte marker `ACPIMODEn`; check.py patches byte 8 in a copy of the ELF to select a fault to inject into the firmware's tables after the hand-off:

| case | mode | expected |
|---|---|---|
| boot | `n` | facts equal QEMU's own DTB for the same machine, hand-off RSDP equals the stub's and the parser's, `dtb=0x0`, T0 runner verdict pass (`T0 BOOT 14`, `T0 END`) |
| dump | `d` | the tables, as an `acpidump` file the host reader reports identically; iasl's device count (if installed) equals the walk's |
| madt-checksum | `c` | `ACPI_CHECKSUM APIC`, no BOOT |
| spcr-unmapped | `u` | `SPCR_UNMAPPED SPCR 0x9040000`, no BOOT |
| gicd-unmapped | `g` | `GICD_UNMAPPED APIC 0x9040000`, no BOOT |
| rsdp-checksum | `r` | `RSDP_CHECKSUM`, no BOOT |

The reference DTB is dumped by QEMU on the host (`-machine ...,dumpdtb=`); the guest never reads it.

## Stubs

- **Early console.** Before the SPCR is parsed, failures print on the fixed virt PL011 at 0x09000000.
- **Azure tables.** Not yet run: they come from AZ01 as `acpidump` captures. The host reader and `vectors/` are ready for them.
