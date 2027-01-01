# integration/el0 (B03): EL0 without Mach-O

A disposable QEMU harness that attaches the A07 trap vectors and a 16 KiB-granule
MMU, enters short raw instruction probes at EL0 from EL1 and checks the actual
exception return state, user fault handling and the privileged abort decision.
No Mach-O, no loader, no Darwin calls beyond `svc #0x80` exit.

```sh
integration/el0/check.sh   # stub host tests, vector check, 5 builds, 6 QEMU runs (~10 s warm)
```

Needs rustup 1.90.0 (root `rust-toolchain.toml`, target `aarch64-unknown-none-softfloat`),
python3 and `qemu-system-aarch64` with `virt-8.2`. Logs: `build/logs/` (git-ignored);
the committed run is `evidence/qemu-check.log`.

## Layout

| Path | What |
|---|---|
| `harness/` | Bare-metal EL1 harness (`src/main.rs`), `run.py` (QEMU driver + verdict), `expect/*.txt` exact transcripts |
| `stubs/mmu/` | **Stub for B01** (`kernel/mmu`): descriptor encoding (host-tested), TCR/MAIR/SCTLR, enable, I-cache sync |
| `vectors/b03-v0.json` | Machine-readable test vector: profile, user layout, every case with its expected outcome, negatives with signatures, full transcripts |
| `evidence/qemu-check.log` | Transcripts, ELF hashes, tool versions of the recorded run |

Uses `kernel/traps` (A07, merged) unchanged as a path dependency: `install_vectors`,
`set_supervisor`, `run_user`, `PROBE_WORDS` and its sentinels.

## What one run proves (QEMU virt-8.2, TCG, `-cpu max`, 1 vCPU, 512 MiB)

User window at VA `0x1_0000_0000`, one L3 table: text (EL0 R-X), rodata (EL0 R--),
**guard (unmapped)**, stack (EL0 RW-, 1 page, initial SP at its top), data (EL0 RW-).
Kernel RAM and the PL011 are identity-mapped 32 MiB blocks, EL1 only, UXN.

- **EL0 SVC, resume, register preservation**: the A07 round trip at EL0 with the MMU on:
  three `svc`s from EL0, each resumed; all 31 sentinels, SP_EL0, ELR (post-SVC) and SPSR
  (EL0t, C set by the supervisor) checked in the supervisor; exit 37 via `svc #0x80`.
- **Protected memory**: EL0 load from kernel data and from MMIO, store to text and to
  read-only data: permission faults with exact FAR and WnR.
- **NX**: EL0 branch to a valid `svc #0x13` placed on the stack, data and rodata pages:
  instruction permission faults, not an exit. Branch into kernel text: permission (level 2).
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
| `--features neg-exec-stack` | stack page UXN cleared | `nx_stack Ok(Exit(13))` |
| `--features neg-kernel-uxn` | kernel RAM UXN cleared | `exec_kernel Ok(Exit(37))` (EL0 ran kernel text) |
| `--features neg-early-abort` | kernel fault between launches | `unplanned kernel panic` |
| `-cpu cortex-a53` | no 16 KiB granule | `FAIL GRANULE tgran16=0` (exact `expect/a53-granule.txt`) |

## Stubs

`stubs/mmu/` stands in for **B01** (`kernel/mmu`, not merged, no branch yet). It is a fixed
harness layout, not a memory manager: no allocation, no unmap or TLB maintenance after
enable, kernel RAM is one RWX EL1 block per 32 MiB (B01 must split text/data and assert
no writable+executable alias), tables are written with the MMU off. When B01 lands, the
harness should take its tables, permissions and cache/TLB operations from `kernel/mmu`
and the stub should be deleted; `expect/pass.txt` must stay byte-identical.

## Limits

- One address space for all launches (fresh frames per launch are B05's). Launches reuse
  the same user pages; only the register frame is fresh.
- No FP/SIMD, no interrupts, global (non-nG) user mappings, no ASIDs.
- TCG only; cache maintenance is issued but TCG does not model caches, so the I-cache
  sync is not proven by this run.
- `-cpu max` as of the recorded QEMU; other CPUs are other profiles.

## Sources

Arm Architecture Reference Manual for A-profile (DDI 0487): VMSAv8-64 descriptors,
AP/PXN/UXN, TCR_EL1, MAIR_EL1, SCTLR_EL1, ID_AA64MMFR0_EL1, ESR/FAR for aborts, DC CVAU /
IC IVAU. QEMU virt memory map (PL011 at `0x09000000`, RAM at `0x40000000`). Original code,
generated with Claude via OpenComputer; Apache-2.0 (root `LICENSE`, A11 decision 1).
