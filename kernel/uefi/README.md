# kernel/uefi: AZ02 UEFI boot stub

A PE/COFF AArch64 UEFI application that loads a Tirol kernel ELF, collects the memory map
and the ACPI RSDP, calls ExitBootServices and enters the kernel at EL1 with a boot-info
block. Developed and tested under QEMU `virt` with EDK2 ArmVirtQemu (AAVMF) firmware.

| Crate | Target | What |
|---|---|---|
| `handoff/` (`tirol-uefi-handoff`) | any, `no_std` | Boot-info block v0 layout and the allocation-free checks both sides use: map shape and freshness, system-table CRC and `BootServices == NULL`, RSDP checksums, configuration-table GUIDs, ELF64 PT_LOAD plan. Host unit tests. |
| `stub/` (`tirol-uefi-stub`) | `aarch64-unknown-uefi` | The stub. Features `neg-skip-ebs`, `neg-stale-key`, `neg-stale-map` build the negative controls. |
| `probe/` (`tirol-uefi-probe`) | `aarch64-unknown-none-softfloat` | The kernel side of the hand-off (linked at 0x40200000 like `kernel/boot`): validates the entry state and the block, prints what it received, `T0 BOOT 14`, `T0 END`, PSCI off. |

No external crates. Original code written from the UEFI 2.10 specification, ACPI 6.5 §5.2.5,
the ELF-64 format and the Arm ARM; see `PROVENANCE.json`.

## Boot flow

1. Firmware boots `\EFI\BOOT\BOOTAA64.EFI` from the FAT ESP (removable-media path).
2. The stub disables the watchdog, requires EL1 (EL2 entry prints `T0 UNSUPPORTED 0 uefi_el2`
   and returns), finds the RSDP (ACPI 2.0 GUID, else 1.0) and DTB in the configuration
   table and prints `TIROL UEFI STUB RSDP … DTB … ST …` through ConOut.
3. It reads `\TIROL\KERNEL.ELF` from its own volume, allocates the PT_LOAD page span at its
   physical address (`AllocateAddress`, `EfiLoaderCode`) and copies the segments (BSS zeroed).
4. It sizes the map, allocates the block (`EfiLoaderData`, header plus map plus 32 spare
   descriptors), then loops `GetMemoryMap` into the block → `ExitBootServices(key)` until
   success (at most 8 tries). Nothing is printed or allocated inside the loop.
5. It writes the header, cleans the kernel, the block, the system table and every ACPI and
   runtime region to PoC, masks DAIF, turns SCTLR_EL1.{M,C,I} off, invalidates the I-cache
   and TLB and branches to `e_entry` with `x0` = block, `x1..x3` = 0.

## Hand-off contract v0 (for AZ03, AZ04, AZ08 and `kernel/boot`)

Entry: EL1, MMU off, D- and I-cache off, DAIF masked, `x0` = physical address of the block
(page aligned), `x1`–`x3` = 0. Boot services are gone; runtime services regions are as the
map says. The kernel image is where its PT_LOAD `p_paddr` says.

Block header, little-endian, 120 bytes (`BootInfo` in `handoff/src/lib.rs`, pinned by
`header_layout_is_pinned`):

| Off | Size | Field | Meaning |
|---:|---:|---|---|
| 0 | 8 | `magic` | `"TIROLUEF"` |
| 8 | 4 | `version` | 0 |
| 12 | 4 | `header_len` | 120; reject smaller |
| 16 | 8 | `block_len` | bytes of the whole block (pages) |
| 24 | 8 | `system_table` | `EFI_SYSTEM_TABLE` (runtime data) |
| 32 | 8 | `rsdp` | ACPI RSDP, 0 if none |
| 40 | 8 | `dtb` | FDT from the config table, 0 if none (AAVMF in ACPI mode) |
| 48 | 8 | `map` | physical address of the map copy (inside the block, after the header) |
| 56 | 8 | `map_len` | bytes of map |
| 64 | 8 | `desc_size` | descriptor stride from GetMemoryMap (48 on EDK2) |
| 72 | 4 | `desc_version` | 1 |
| 76 | 4 | `flags` | bit 0: stub claims ExitBootServices succeeded |
| 80 | 8 | `map_key` | the key the successful ExitBootServices consumed |
| 88 | 8 | `kernel_start` | first page of the loaded PT_LOAD span |
| 96 | 8 | `kernel_end` | end of that span (4 KiB aligned) |
| 104 | 8 | `entry` | ELF entry the stub jumped to |
| 112 | 4 | `stub_el` | CurrentEL seen by the stub (1) |
| 116 | 4 | `ebs_attempts` | ExitBootServices calls made |

Map descriptors are `EFI_MEMORY_DESCRIPTOR` (type u32 at 0, physical start u64 at 8,
pages u64 at 24, attribute u64 at 32) at `desc_size` stride.

A consumer must not trust `flags`; `probe/` shows the independent checks: the block and the
kernel pages are loader memory in the map (else the map is stale), the system table's CRC
is valid and its `BootServices` and `ConOut` are NULL (else ExitBootServices did not
succeed), and the RSDP checksums hold.

### Proposed `kernel/boot` hook (not in this ticket)

`kernel/boot`'s `_start` overwrites `x0` and reads the DTB at RAM base, so it cannot take this
block unchanged. A hook for its owner: keep `x0` in a callee-saved register across BSS
clearing, pass it to `boot()`, and when it points at `"TIROLUEF"` build `BootInfo` from the
UEFI map (RAM) and, after AZ03/AZ04, from ACPI (console from SPCR) instead of the DTB.
`probe/` stands in for that path meanwhile.

## Checks

```sh
kernel/uefi/check.sh            # host + QEMU, ~45 s; evidence in build/az02-evidence
kernel/uefi/check.sh --host     # fmt, unit tests, checker self-test, all builds
```

Needs rustup 1.90.0 (the script adds `aarch64-unknown-uefi`), `qemu-system-aarch64` with
`virt-8.2`, mtools, python3 and AAVMF (`qemu-efi-aarch64` on Debian, or `AAVMF_CODE=…`).

Each case makes a fresh 32 MiB FAT16 ESP with mtools, boots it through the reference T0
runner (`qa/runner/t0.py`, expected `T0 BOOT 14`, `T0 END`; chatter limit raised to 64 KiB
for firmware output) and `check.py` grades the transcript independently:

| Case | Expected |
|---|---|
| `positive-512`, `positive-1024` | T0 `pass`. The RSDP, system table and DTB the stub saw before ExitBootServices equal what the kernel received; the printed map is aligned, non-overlapping, matches the kernel's digest and count, and its RAM sums to exactly `-m`; the ELF's PT_LOAD pages (read from the file) are `loader_code`; the block is `loader_data`; the RSDP is ACPI 2.0 with an XSDT in ACPI memory; no firmware timer left armed. |
| `negative-skip-ebs` | stub never calls ExitBootServices → `T0 PANIC uefi_boot_services_live` |
| `negative-stale-key` | stub reads the map, allocates a page, exits with the old key and ignores the error → `T0 PANIC uefi_boot_services_live` |
| `negative-stale-map` | stub exits correctly but hands over a map taken before the block was allocated → `T0 PANIC uefi_stale_map` |

`test_check.py` replays the recorded transcripts in `vectors/` through the grader and checks
that tampered copies (RSDP mismatch, missing or altered descriptor, wrong RAM size, kernel
not loader memory, wrong panic reason) fail.

## Limits

- QEMU TCG only. Real Azure boots are GAZ's, under the coordinator's spend rules.
- EL2 entry is reported unsupported, not handled. Single CPU; secondaries are not touched.
- The probe's console is QEMU's PL011 at 0x09000000; AZ04 replaces it with SPCR.
- The kernel ELF is loaded at its fixed physical address; if firmware owns those pages the
  stub prints `TIROL UEFI STUB FAIL kernel_pages …` and returns (no relocation in v0).
