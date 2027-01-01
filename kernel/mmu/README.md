# tirol-mmu (B01)

16 KiB stage-1 translation for Tirol on QEMU virt: the EL1 kernel map, separate EL0 address spaces, TLB and cache maintenance, and W^X across aliases. The library is `no_std` and host-tested. A private link harness (`src/main.rs`, `src/guest.rs`, `src/entry.S`, `link.ld`) runs it on the emulated CPU.

```sh
kernel/mmu/check.sh           # fmt, clippy (host + aarch64), 19 Rust host tests, checker tests, 3 guest builds, readelf
kernel/mmu/check.sh --qemu    # plus the harness under QEMU at 256 and 512 MiB and the two negative builds
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, `clippy` and `rustfmt`, plus `readelf` and `python3`. `--qemu` also needs `qemu-system-aarch64` 10 with `virt-8.2`. Builds go to `build/b01*` (gitignored). Guest builds are `--release`, because the debug build is too slow under TCG.

## Design

- **Geometry.** 47-bit VA, 16 KiB granule, three levels: L1 resolves VA bits 46:36, L2 bits 35:25, L3 bits 24:14. Each table is one 2048-entry frame. Only table and page descriptors are written; a block on read is an error.
- **Registers.** TCR T0SZ = T1SZ = 17, TG0/TG1 16 KiB, inner-shareable write-back walks, 8-bit ASID from TTBR0. MAIR index 0 is normal write-back, index 1 is Device-nGnRE. SCTLR sets M, C, I, SA, SA0 and WXN, and clears A.
- **Kernel (TTBR1).** Linear map, KVA = PA + `0xFFFF_8000_0000_0000`. `kmap::plan` derives it from A01's `BootInfo` and the linker symbols:

  | Region | Permission |
  |---|---|
  | DTB window | R |
  | text | RX |
  | rodata | R |
  | data/BSS | RW |
  | stack | RW |
  | input page | R |
  | free RAM | RW |
  | PL011 | Device RW |

  Every kernel page is UXN and has no EL0 access. The page below the stack is left unmapped as a guard. No region is both writable and executable.
- **User (TTBR0).** One root per ASID, built by applying A06 `Action`s (`machine::Hw`, `machine::Phys`, `machine::Mmu`). User pages are nG and PXN. RX and RW/NX come from the A06 permission.
- **Aliases.** While a frame is user-executable, its kernel linear alias is remapped read-only. `Mmu::kernel_write` (program loading) flips the alias to RW, writes, flips it back to R, then cleans the D-cache to PoU and invalidates the I-cache. `alias::check` walks every root and rejects any frame that is writable through one mapping and executable through another.
- **Maintenance order.**
  - Change or unmap: `tlbi vae1is` (user) or `vaae1is` (kernel), then `dsb ish; isb`, and only then release the frame.
  - Destroy: `tlbi aside1is`.
  - New table chains are allocated and zeroed first, linked bottom-up, and published with a single store of the top entry. A failure part-way therefore frees frames that were never reachable.
- **Partial failure.** Every allocation point can fail without leaking. The host tests inject a failure at each one; the guest injects failures at table@0/1 and frame@0/1 and checks that the frame and table counts are restored.

## Boot path in the harness

A01's `parse_virt` cannot run with the MMU off when it is linked high: it compares the DTB against a constant through an absolute high address, which faults at the physical address. The harness therefore boots in two stages:

1. `boot_early`, MMU off: integer work on linker symbols only. It builds a bootstrap TTBR1 map from a BSS table pool, plus a one-page TTBR0 identity map of `.text.boot`.
2. `mmu_on`: turns the MMU on and branches high.
3. `kmain`: parses the DTB through its kernel address, runs `tirol_boot::plan` and `kmap::plan`, and builds the final map. It switches TTBR1 to the final map, and TTBR0 to an empty root (the identity page is gone).

**Integration note.** The merged A01 links `kernel/boot` low, at VMA = PA. Taking this map into the real kernel needs A01's link layout moved to the TTBR1 high half (or an equivalent identity stage). That is listed as a child ticket.

## Evidence (`--qemu`)

`check.py` does not trust the guest's PASS lines. From the transcript, the A01 spans and the ELF symbols it recomputes the following, then compares the guest output against them:

- every kernel and user AT translation: permission, fault level and linear PA;
- each EL0 exception: EC, FSC, WnR, fault address and result register;
- the KMAP against the spans and symbols: region permissions, guard page, overlaps and page count;
- the TCR, MAIR and SCTLR fields;
- rollback and cleanup counts.

`test_check.py` mutates the recorded transcript in 34 ways (a writable text page, a mapped guard, a stale TLB or icache result, a leak, a missing check, the wrong TCR, and so on); each mutation must be rejected.

| Case | Shows |
|---|---|
| `clean-256`, `clean-512` | The final EL1 map from BootInfo. 16 KiB AT walks agree with the software walk. Guard, above-stack, above-RAM and L1-hole addresses fault at L3/L3/L2/L1. EL0: text RX, data and stack RW/NX; exec-data, write-text, guard, unmapped L2/L1, kernel data/UART/text all fault with the architectural codes. Protect, then write faults. Icache sync is seen by EL0. ASID isolation. Unmap, then read faults. Rollback at 4 points. Both spaces destroyed leave no frames, tables or ASIDs. No kernel page is W+X; no alias is writable while executable. |
| `negative-skip-tlbi` | With TLBI suppressed, exactly `protect-then-write` fails: the write lands through the stale RW entry. |
| `negative-keep-alias` | With the alias flip suppressed, exactly the four alias checks fail. |

`evidence/` holds serial transcripts, `readelf` output, symbols, `results.json` and `environment.json` from a `check.sh --qemu` run in `debian:trixie-slim` with the same install steps as the Actions components job.

## Unknowns

- **Icache.** TCG detects self-modifying code, so a missing I-cache invalidate is not observable under QEMU. `icache-after` shows that the new code runs, not that the maintenance was needed. This needs hardware or a cache model.
- **`skip-tlbi` and `unmap-then-read`.** `unmap-then-read` still passes in the `skip-tlbi` build, probably because later TLBIs (ASID switch, alias flips) flush the stale entry. So only the protect path is a proven TLB negative.
- **Unmap and empty tables.** Unmap leaves empty intermediate tables in place until `destroy`. They are bounded by the address space and reclaimed on destroy.
- **SMP.** Single vCPU only. Broadcast TLBIs are used, but nothing has been tested with more than one CPU. ASID rollover is not handled (A06 caps at 255 live ASIDs).
