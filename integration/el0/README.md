# integration/el0 (B03): EL0 without Mach-O

A disposable QEMU harness that attaches the A07 trap vectors and a 16 KiB-granule
MMU, enters short raw instruction probes at EL0 from EL1 and checks the actual
exception return state, user fault handling and the privileged abort decision.
No Mach-O, no loader, no Darwin calls beyond `svc #0x80` exit.

```sh
integration/el0/check.sh   # fmt, vector check, 5 builds, 6 QEMU runs (~10 s warm)
```

Needs rustup 1.90.0 (root `rust-toolchain.toml`, target `aarch64-unknown-none-softfloat`),
python3 and `qemu-system-aarch64` with `virt-8.2`. Logs: `build/logs/` (git-ignored);
the committed run is `evidence/qemu-check.log`.

## Layout

| Path | What |
|---|---|
| `harness/` | Bare-metal EL1 harness (`src/main.rs`), `run.py` (QEMU driver + verdict), `expect/*.txt` exact transcripts |
| `vectors/b03-v0.json` | Machine-readable test vector: profile, user layout, every case with its expected outcome, negatives with signatures, full transcripts |
| `evidence/qemu-check.log` | Transcripts, ELF hashes, tool versions of the recorded run |

Uses two merged crates unchanged as path dependencies:

- `kernel/traps` (A07): `install_vectors`, `set_supervisor`, `run_user`, `PROBE_WORDS` and its sentinels.
- `kernel/mmu` (B01): `desc::page`/`desc::tcr`/`desc::MAIR` encode every descriptor and register, `table::ensure`/`install`/`walk` build the tables, and `alias::check` must report no W+X leaf or alias before EL0 runs (`EL0Q WX CLEAN`).

The harness itself supplies only glue: an identity `Memory`, a bump table pool, the MMU-on
sequence (SCTLR bits as in B01's guest: M, C, I, SA, SA0, WXN), the 16 KiB granule check
and the I-cache sync after the user frames are written.

## What one run proves (QEMU virt-8.2, TCG, `-cpu max`, 1 vCPU, 512 MiB)

47-bit VA, three levels, pages only (B01 writes no blocks). TTBR0 holds the user window and
the identity-mapped harness kernel; TTBR1 is an empty root.

- User window at VA `0x1_0000_0000`, one L3 table, nG: text (EL0 R-X), rodata (EL0 R--),
  **guard (unmapped)**, stack (EL0 RW-, 1 page, initial SP at its top), data (EL0 RW-).
- Harness kernel, global, EL1 only, UXN: text R-X, rodata R--, data/BSS/stack RW-, PL011
  Device RW. The kernel alias of every user frame is R--: user frames are written with the
  MMU off, and afterwards the kernel can read (to check EL0 stores) but not write them.

- **EL0 SVC, resume, register preservation**: the A07 round trip at EL0 with the MMU on:
  three `svc`s from EL0, each resumed; all 31 sentinels, SP_EL0, ELR (post-SVC) and SPSR
  (EL0t, C set by the supervisor) checked in the supervisor; exit 37 via `svc #0x80`.
- **Protected memory**: EL0 load from kernel data and from MMIO, store to text and to
  read-only data: permission faults with exact FAR and WnR.
- **NX**: EL0 branch to a valid `svc #0x13` placed on the stack, data and rodata pages:
  instruction permission faults, not an exit. Branch into kernel text: permission (level 3).
- **Guard**: load from the guard page, the contract v0 probe (initial SP minus two pages)
  and a branch into it: translation faults at level 3.
- **Each user fault allows another launch**: every fault case is followed by a fresh
  launch that must exit 37. A supervisor fix-up (ELR+4) resumes the same run after a fault.
  Registers in every faulting frame equal what went in.
- **Privileged abort decision**: the run ends with an EL1 load from the guard page; the
  trap layer must report `KPANIC vector=4 ec=25` and halt. Any KPANIC that is not right
  after `KERNEL_ABORT_NEXT` fails the run as an unplanned kernel panic.

## Negative controls (all must be rejected, see `check.sh`)

| Build / run | Weakens | Must show |
|---|---|---|
| `--features neg-map-guard` | guard page mapped | `guard_read Ok(Exit(13))`, kernel read returns |
| `--features neg-exec-stack` | stack UXN cleared by hand (B01 refuses W+X), WXN off | `WX Leaf` from `alias::check` and `nx_stack Ok(Exit(13))` |
| `--features neg-kernel-uxn` | kernel text UXN cleared by hand | `exec_kernel Ok(Exit(37))` (EL0 ran kernel text) |
| `--features neg-early-abort` | kernel fault between launches | `unplanned kernel panic` |
| `-cpu cortex-a53` | no 16 KiB granule | `FAIL GRANULE tgran16=0` (exact `expect/a53-granule.txt`) |

## Stubs

None. The B01 stub used before B01 merged was replaced by `kernel/mmu`. The switch changed
the reference transcript in three expected ways: `va_bits=36` became `47` (B01's geometry),
the `WX CLEAN` line was added, and the kernel-data, MMIO and kernel-text faults moved from
level 2 to level 3 (B01 maps 16 KiB pages, never 32 MiB blocks). Every other line is unchanged.

## Limits

- One address space for all launches (fresh frames per launch are B05's). Launches reuse
  the same user pages; only the register frame is fresh.
- No FP/SIMD, no interrupts. User pages are nG but run with ASID 0 only.
- The harness kernel is linked low and identity-mapped in TTBR0, not B01's TTBR1 linear
  map: moving A01's link layout high is B01's listed child ticket. `alias::check` therefore
  sees the kernel pages as TTBR0 leaves (checked pairwise) and an empty TTBR1 root.
- B01's `Machine`/A06 adapter (spaces, ASIDs, unmap, rollback) is not exercised here; the
  harness builds one fixed space with B01's table editor.
- TCG only; cache maintenance is issued but TCG does not model caches, so the I-cache
  sync is not proven by this run.
- `-cpu max` as of the recorded QEMU; other CPUs are other profiles.

## Sources

Arm Architecture Reference Manual for A-profile (DDI 0487): VMSAv8-64 descriptors,
AP/PXN/UXN, TCR_EL1, MAIR_EL1, SCTLR_EL1, ID_AA64MMFR0_EL1, ESR/FAR for aborts, DC CVAU /
IC IVAU. QEMU virt memory map (PL011 at `0x09000000`, RAM at `0x40000000`). Original code,
generated with Claude via OpenComputer; Apache-2.0 (root `LICENSE`, A11 decision 1).
