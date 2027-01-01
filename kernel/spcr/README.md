# AZ04: console through SPCR

`tirol-spcr` finds the boot console from the ACPI SPCR table and drives it. It targets Azure Arm64 VMs, whose console is a PL011 or SBSA generic UART that Azure's serial console and boot diagnostics read. QEMU virt serves as the test machine.

- `src/lib.rs` has `parse(bytes) -> Console`, which checks the header, length, checksum and revision. It accepts interface types 0x03 PL011, 0x0d SBSA-32 and 0x0e SBSA. It requires a system-memory GAS, a 32-bit-compatible access, and a non-zero, aligned base whose 4 KiB window does not wrap. `check_placement` refuses a window that overlaps RAM. `Uart` is a polled, transmit-only driver that makes 32-bit accesses to DR/FR and leaves baud and line control as the firmware set them. `is_pl011` checks the ID registers.
- Each refusal has a stable name, such as `SPCR_INTERFACE`, `SPCR_CHECKSUM`, `SPCR_IN_RAM` or `SPCR_NOT_PL011`. The kernel prints it on the early console as `TIROL FAIL <NAME> [0x<value>]` instead of failing silently.
- `src/main.rs` is the QEMU probe. It prints nothing until the SPCR console resolves, then prints all of its output on that UART:

```
TIROL BOOT
TIROL SPCR v=0 rev=2 type=0x03 iface=pl011 base=0x0000000009000000 width=32 access=3 baud=9600 gsiv=33 table=0x402117c7
TIROL CONSOLE SPCR
TIROL READY
```

## Run

```sh
kernel/spcr/check.sh           # fmt, 14 Rust host tests, 5 checker self-tests, guest build
kernel/spcr/check.sh --qemu    # plus the 8 QEMU cases below (about 5 s)
```

| Case | What it shows |
|---|---|
| `spcr-virt-8.2`, `spcr-virt` | The console comes from QEMU's own SPCR, reached through RSDP and XSDT. Nothing is printed on the second port. |
| `spcr-moved-to-uart1` | If SPCR is re-pointed at virt's second PL011 (0x09040000), all output moves to serial port 2 and port 1 stays empty. This shows that the console comes from SPCR alone. |
| `neg-wrong-interface` | Interface type 0x00 (16550) with a valid checksum produces only `TIROL FAIL SPCR_INTERFACE 0x0` on the early console. |
| `neg-checksum` | `TIROL FAIL SPCR_CHECKSUM` |
| `neg-base-in-ram` | `TIROL FAIL SPCR_IN_RAM 0x40000000` |
| `neg-base-not-uart` | If the base points at virt's PL031 RTC, the ID check prints `TIROL FAIL SPCR_NOT_PL011 0x9010000`. |
| `neg-no-acpi` | `acpi=off` prints `TIROL FAIL ACPI_FW_CFG`. |

The host passes test-only mutations as the fw_cfg file `opt/tirol/spcr-mutation`. A normal boot does not have that file. Evidence from QEMU 11.1.2 and Rust 1.90.0 is in `evidence/`.

## Stubs

These stand in for inputs that are not merged yet. Replace them when the inputs land:

- **ACPI source (AZ02 + AZ03).** `src/standin.rs` loads QEMU's `etc/acpi/rsdp`, `etc/acpi/tables` and `etc/table-loader` through fw_cfg at 0x09020000. It runs the loader's ADD_POINTER/ADD_CHECKSUM steps, as firmware would, and then walks RSDP → XSDT → SPCR. On Azure, AZ03's parser will take the RSDP from the AZ02 UEFI config table and hand over the SPCR bytes. `parse()` takes those bytes unchanged.
- **Parsed SPCR record.** `Console` is this crate's own record. If AZ03 produces its own SPCR record, this crate should take AZ03's record, or AZ03 should call `parse`. Either way, the driver only needs `interface`, `base` and `access_size`.
- **Early console and RAM map.** `EARLY_UART` (0x09000000) and `RAM` (0x40000000 plus 512 MiB) are constants for the QEMU virt profile. On Azure, they will come from AZ02's boot-info block. Azure's real SPCR interface type and base are still unknown. AZ01 is expected to capture them.

## Not done here

- Running on a real Azure VM and fetching `az vm boot-diagnostics get-boot-log`. This needs the AZ02 stub and the AZ08 image, and the coordinator will run it under the spend rules. No VM was started.
- Receive, interrupts, and baud programming. The firmware-configured console is transmit-only.
