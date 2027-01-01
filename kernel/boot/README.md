# Tirol boot probe

This independent, dependency-free Rust crate builds a freestanding ARM64 ELF. It exercises privileged entry and polled serial output on a single QEMU virt CPU. It has no filesystem, userspace, Apple binaries or Mach-O loader.

## Run the crate by itself

From this directory with the repository's Rust toolchain installed, run

```sh
cargo test --lib --locked
cargo build --locked --target aarch64-unknown-none-softfloat
qemu-system-aarch64 \
  -machine virt-8.2,gic-version=3,virtualization=off,secure=off \
  -cpu max -accel tcg -m 512M -smp 1 \
  -display none -monitor none -serial stdio -nic none -no-reboot \
  -kernel target/aarch64-unknown-none-softfloat/debug/tirol-boot
```

Use a QEMU package that lists the chosen board under `-machine help`. A healthy boot prints

```
TIROL BOOT
TIROL EL 1
TIROL RAM_MIB 512
TIROL GRANULE_KIB 16
TIROL READY
```

The guest parks in WFE. Stop a manual run with Ctrl+C or terminate QEMU from another terminal. For a negative control, rebuild with `--features force-panic` and rerun the same command. The final line should become `TIROL PANIC`. Rebuild without that flag to restore the default executable.

## Hardware contract

- For QEMU's bare-metal ELF path, the device tree begins at RAM base 0x40000000. The linker reserves 2 MiB below the first ELF load segment at 0x40200000. The stack is 128 KiB. The guest checks EL1, initializes BSS, installs fatal vectors and keeps interrupts masked.
- This profile assumes the primary PL011 at 0x09000000 for early diagnostics. An allocation-free parser checks the device tree for that UART and reads the size of the single memory bank. Only v17 flat trees with 64-bit root address and size fields are supported. No need for a host DTB file.
- The granule event means the CPU advertises stage-one 16 KiB support through ID_AA64MMFR0_EL1.TGran16. The MMU remains off. Translation, protection and user tasks require their own tests.

The host tests exercise truncated inputs, invalid offsets, broken sizes, console mismatch, two RAM capacities and the granule field.

## BootInfo v0 and the layout record (A01)

`plan()` in `src/lib.rs` builds `BootInfo` from the device tree, the linker symbols and the CPU ID registers. Every span is physical and half-open. The MMU is off, so virtual equals physical.

| Span | Source | 256 MiB / 512 MiB guest |
|---|---|---|
| `ram` | DTB memory node | `0x40000000-0x50000000` / `-0x60000000` |
| `dtb` | DTB `totalsize` | `0x40000000-0x40100000` (QEMU pads the tree to 1 MiB) |
| `dtb_reserved` | fixed window below the kernel | `0x40000000-0x40200000` |
| `kernel` | `__kernel_start..__stack_bottom` | `0x40200000-0x40210000` |
| `stack` | `__stack_bottom..__stack_top` | `0x40210000-0x40230000` |
| `input` | fixed `INPUT_BASE`, one 16 KiB page | `0x41000000-0x41004000` |
| `console` | DTB PL011 `reg`, must equal the board window | `0x09000000-0x09001000` |
| `free` | first page above every reserved span to the end of RAM | `0x41004000-` end of RAM |

It also carries `el`, `page_shift` 14 and `MIDR_EL1`, `ID_AA64MMFR0_EL1` and `ID_AA64PFR0_EL1`. The plan fails closed, printing `TIROL FAIL <reason>` instead of READY, when a reserved span is unaligned (`UNALIGNED`), outside RAM (`OUTSIDE_RAM`), overlapping another one or a console inside RAM (`OVERLAP`), wraps (`OVERFLOW`), leaves no free frame (`NO_FREE_FRAMES`) or RAM exceeds the advertised physical address range (`PA_RANGE`). The DTB parser now also rejects a non-empty memory reservation block and a PL011 window other than 4 KiB. After the tree check, the guest reads the PL011 peripheral and PrimeCell ID registers and fails `CONSOLE` unless they identify a PL011.

The default build prints the same five `TIROL` lines as before, so `make smoke` and `qa/runner` are unchanged. The `layout-record` feature prints the structured record between `GRANULE_KIB` and `READY`:

```
TIROL INFO v=0 el=1 page_shift=14 midr=0x… mmfr0=0x… pfr0=0x…
TIROL SPAN <name> 0x<start> 0x<end>        eight lines in the order of the table
TIROL INPUT <32 lower-case hex>            the 16 bytes the host loaded at INPUT_BASE
TIROL LAYOUT v=0 spans=8
```

The host loads the challenge with `-device loader,file=<16 bytes>,addr=0x41000000,force-raw=on`. The page is outside every ELF segment, so QEMU's ELF loader never touches it and BSS clearing does not reach it. The gap `0x40230000-0x41000000` is neither reserved nor handed out in v0.

## A01 checks

From the repository root, with the toolchain, QEMU 10 (`virt-8.2`), `readelf` and optionally `dtc`:

```sh
kernel/boot/check.sh --qemu build/a01-evidence
```

It runs `cargo fmt --check`, the Rust host tests, `kernel/boot/test_check.py` and these guest cases through `kernel/boot/check.py`:

| Case | Expected |
|---|---|
| `layout-256`, `layout-512` | Full record with fresh random input. The checker independently re-reads the ELF PT_LOAD headers, checks disjoint aligned reserved spans, a free range to the end of RAM and that the input bytes match. It writes `manifest-<ram>.json`. |
| `stale-input-rejected` | Boot without loading input. The zero page must be rejected against fresh bytes. |
| `forced-panic` | `force-panic,layout-record` build ends `TIROL PANIC` with no `LAYOUT` or `READY`. |
| `granule-cortex-a53` | `TIROL FAIL GRANULE`. |
| `ram-16-no-input-page` | 16 MiB ends at the input page: `TIROL FAIL OUTSIDE_RAM`. |

The default build is still covered by `make smoke`. `vectors/record-host.txt` is the expected record for a fixed host `BootInfo`, and `vectors/transcript-512.txt` is the checker's positive sample, mutated by `test_check.py` for its negative cases. `evidence/` holds one run: transcripts, manifests, `readelf` output, symbols, the QEMU device map (`virt-*.dts`) and tool versions.

## UEFI boot-info handoff (A01-1)

Under AZ02's UEFI stub (`kernel/uefi`) the kernel is entered at EL1, MMU off, with x0 pointing at a boot-info block (magic `TIROLUEF`, `kernel/uefi/handoff` layout v0: header, then the final UEFI memory map). Under QEMU's `-kernel` path x0 is 0 or the DTB at RAM base. `entry.S` keeps x0 in x19 and passes it to `boot(x0)`.

- `uefi::source(x0)`: 0 or `RAM_BASE` is the DTB path, unchanged. Anything else is a block, and the kernel never falls back to the DTB window: after ExitBootServices, RAM base is firmware-owned memory and may hold a stale tree (the pre-A01-1 kernel reads QEMU's leftover DTB there under AAVMF and hands out the ACPI tables and runtime-services memory as free frames).
- `uefi::accept(x0, phys, mmfr0)` trusts nothing it has not checked: pointer alignment and range, magic, version, header and block lengths, map inside the block, descriptor version and stride, every descriptor (known type, page-aligned, nonzero, no overflow, disjoint from the others), the block and the loaded kernel still typed `LoaderData`/`LoaderCode` in the map (stale map), the ExitBootServices flag, the system table (signature, header size, CRC32, ConIn/ConOut/StdErr/BootServices all NULL, in runtime memory), the RSDP (signature, 20-byte checksum, and for revision 2+ length and extended checksum; in ACPI or runtime memory) and one RAM bank from `RAM_BASE` that holds the block and the kernel.
- `uefi::plan_uefi` builds the same `BootInfo` v0 from the map: `ram` is that bank, `dtb` is the block, `dtb_reserved` the block rounded out to 16 KiB, the console is the fixed PL011 window (no DTB to read it from), the input page must be conventional memory, and `free` is the longest run of usable memory (`Conventional`, `BootServicesCode/Data`) that avoids every reserved span.
- Any failure prints `TIROL FAIL UEFI_<NAME>` (`UefiError::name`) right after `TIROL EL 1`, before any record; `UefiError::t0` gives the lower-case reason for a `T0 PANIC` line.

A good block prints `TIROL UEFI RSDP 0x…` right after `TIROL EL 1`. The `layout-record` build also prints `TIROL UEFI BLOCK/RSDP/MAP` lines before `TIROL INFO`. `BootInfo`, `LayoutError` and the DTB path are unchanged, so existing consumers build as before (`tirol-uefi-handoff` is a dev-dependency only, for the host tests).

Check, from the repository root, with mtools, AAVMF (Debian `qemu-efi-aarch64`, or `AAVMF_CODE=`) and the `aarch64-unknown-uefi` target added:

```sh
kernel/boot/check.sh --uefi build/a011-evidence
```

It builds AZ02's stub (unchanged) and its three negative stubs, three kernel tamper builds, and runs `check_uefi.py` (self-tested by `test_check_uefi.py`, which also runs in the plain host check):

| Case | Expected |
|---|---|
| `uefi-acpi-512`, `uefi-acpi-1024` | ACPI-only boot (stub saw no DTB). The RSDP, system table and block the stub printed before ExitBootServices equal the kernel's; the kernel image equals the stub's load span and the ELF; the v0 record is consistent, its `free` range holds none of the RSDP, system table or block, and the input page holds the fresh bytes. |
| `tamper-magic` (`uefi-tamper-magic`) | one magic byte flipped: `TIROL FAIL UEFI_MAGIC` |
| `tamper-rsdp` (`uefi-tamper-rsdp`) | RSDP OEMID byte flipped, checksum now wrong: `TIROL FAIL UEFI_RSDP` |
| `tamper-st` (`uefi-tamper-st`) | system-table FirmwareRevision flipped, CRC32 now wrong: `TIROL FAIL UEFI_SYSTEM_TABLE` |
| `stub-skip-ebs`, `stub-stale-key` | AZ02 negative stubs: `TIROL FAIL UEFI_BOOT_SERVICES_LIVE` |
| `stub-stale-map` | AZ02 negative stub: `TIROL FAIL UEFI_STALE_MAP` |

No negative may print READY, LAYOUT, a SPAN or the RSDP line. `vectors/uefi-prefix-main-512.txt` is main's kernel before this change under the same stub: it reaches READY from the stale DTB and the checker rejects it. The tamper features only exist for these controls.

`tools/g1_uefi.py` boots a G1 kernel ELF the same way and judges it with the unchanged T0 runner; `evidence/a01-1/` holds its records for a patched copy of `integration/raw` (`g1-uefi.patch`, not applied: `integration/raw` is B06's).

## References

- [QEMU generic loader](https://www.qemu.org/docs/master/system/generic-loader.html)
- Arm PrimeCell UART (PL011) Technical Reference Manual, identification registers

- [QEMU ARM virt and bare-metal boot protocol](https://www.qemu.org/docs/master/system/arm/virt.html)
- [Flattened devicetree format](https://devicetree-specification.readthedocs.io/en/stable/flattened-format.html)
- [Arm memory model features register](https://support.arm.com/documentation/ddi0601/2026-06/AArch64-Registers/ID-AA64MMFR0-EL1--AArch64-Memory-Model-Feature-Register-0)
