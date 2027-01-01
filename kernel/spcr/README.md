# AZ04: console through SPCR

`tirol-spcr` puts the boot console on the UART that the ACPI SPCR table names. On Azure Arm64 that UART (PL011 or SBSA generic UART) is what the serial console and boot diagnostics read. QEMU virt, booted through AAVMF and AZ02's UEFI stub, is the test machine.

- Discovery is AZ03's: `tirol_acpi::discover(mem, rsdp, ram)` walks RSDP → XSDT → SPCR, with the RSDP and the RAM spans taken from AZ02's `TIROLUEF` boot-info block and its UEFI memory map. It refuses an unsupported interface type (`SPCR_INTERFACE`), a bad checksum (`ACPI_CHECKSUM`) and a base inside RAM (`SPCR_ADDRESS`).
- `src/lib.rs` adds what needs the device. `select` checks that the 4 KiB window lies outside RAM (`SPCR_ADDRESS`), that the flag register answers a load (`SPCR_UNMAPPED`), and that a PL011 carries the PL011 ID words (`SPCR_NOT_UART`). `Uart` is a polled, transmit-only driver with 32-bit DR/FR accesses that leaves baud and line control as the firmware set them.
- `src/main.rs` is the guest. It prints nothing until `select` accepts the SPCR UART, then prints everything on that UART only:

```
TIROL SPCR HANDOFF block=0x5cb40000 rsdp=0x5cb43018 dtb=0x0 ram_spans=1
TIROL SPCR CONSOLE type=pl011 base=0x9000000 access=3 width=32 gsiv=33 baud=3 rev=2 table=0x5cb43e98
T0 BOOT 14
T0 END
```

A refusal is `TIROL ACPI FAIL <NAME> SPCR <addr>` and `T0 PANIC spcr <NAME>` on the early console, never silence.

## Run

```sh
kernel/spcr/check.sh           # fmt, 6 Rust host tests, 6 checker self-tests, guest build
kernel/spcr/check.sh --qemu    # plus the 7 QEMU cases below, through AAVMF + the AZ02 stub
```

| Case | What it shows |
|---|---|
| `boot` | The console is QEMU's own SPCR UART, and it equals the `stdout-path` UART in QEMU's device tree (dumped on the host, never given to the guest). |
| `uart1` | SPCR re-pointed at virt's second PL011 (0x09040000, checksum fixed): every guest line moves to port 2, and port 1 carries only firmware and stub output. The console comes from SPCR alone. |
| `wrong-interface` | Interface type 0x00 (16550), valid checksum: `TIROL ACPI FAIL SPCR_INTERFACE SPCR <table>` |
| `spcr-checksum` | `TIROL ACPI FAIL ACPI_CHECKSUM SPCR <table>` |
| `spcr-unmapped` | The same 0x09040000 table as `uart1`, with no second UART: `SPCR_UNMAPPED SPCR 0x9040000` |
| `spcr-not-uart` | Base at virt's PL031 RTC: `SPCR_NOT_UART SPCR 0x9010000` |
| `spcr-in-ram` | Base at the start of RAM: `SPCR_ADDRESS SPCR 0x40000000` |

Faults are injected by patching the `SPCRMODE` marker in a copy of the ELF; the built image always runs unmodified. Evidence from QEMU 11.1.2 (its edk2-aarch64 firmware) and Rust 1.90.0 is in `evidence/`.

## Stubs

- **Early console.** `EARLY_UART` (0x09000000) is QEMU virt's first PL011. AZ02's boot-info block names no UART, and the UEFI map lists only flash and the RTC as MMIO, so the guest can only check that the constant does not overlap RAM in the map before it writes there. On Azure the early console must come from a boot-info field or the stub's own record; that is not AZ04's to add.

## Not done here

- Running on a real Azure VM and fetching `az vm boot-diagnostics get-boot-log`. This comes with AZ08, under the coordinator's spend rules. No VM was started.
- Receive, interrupts and baud programming. The firmware-configured console is transmit-only.
