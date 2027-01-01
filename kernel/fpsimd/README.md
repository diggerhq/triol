# kernel/fpsimd (B08): FP/SIMD for EL0 user code

Lets EL0 execute FP/SIMD (`CPACR_EL1.FPEN = 0b11`) and keeps one task's V0–V31,
FPCR and FPSR intact across every trap, so ordinary compiled arm64 code runs.
Multi-thread switching (save one thread, restore another) is F03's; it uses the
same state type and routines.

```sh
kernel/fpsimd/check.sh          # fmt, 6 host tests, symbols/layout, C API compile
kernel/fpsimd/check.sh --qemu   # plus the QEMU harness: positive run + 2 negatives (~15 s warm)
```

Needs rustup 1.90.0 (`aarch64-unknown-none-softfloat`, `llvm-tools`), clang + lld +
llvm-objcopy (the EL0 C program), python3 and `qemu-system-aarch64` with `virt-8.2`.
Logs: `build/logs/` (git-ignored); the recorded run is `evidence/qemu-check.log`.

## API

Rust (`tirol_fpsimd`, no dependencies):

| Item | What |
|---|---|
| `FpState` | `repr(C, align(16))`: `v: [u128; 32]`, `fpcr`, `fpsr`. 528 bytes; FPCR at 512, FPSR at 520. Same layout as F03's draft `FpState`. |
| `FpState::INITIAL` | All zero: what a new task starts with (round to nearest, no flags). |
| `FpState::first_diff` | First differing register (`v13`, `fpcr`, …), for preservation tests. |
| `Fpen` | CPACR_EL1.FPEN: `TrapAll` (0b00), `El1Only` (0b01, EL0 traps with EC 0x07), `None` (0b11). |
| `arch::enable_el0()` | FPEN = 0b11, ISB. |
| `arch::set_fpen` / `arch::fpen` | Set / read FPEN. |
| `arch::save(&mut FpState)` / `arch::restore(&FpState)` | Move the live FP/SIMD file. |
| `arch::preserve(&mut task, \|st\| ...)` | Trap-path wrapper: save into `task`, run the handler, restore. Wrap every supervisor callback that may resume the task. |
| `arch::start_task(&mut task)` | Enable EL0 access and load `INITIAL` before the first entry (no kernel or previous-task values leak). |

C (`include/tirol_fpsimd.h`, assemble `src/fpsimd.S` with clang, no libc headers):
`struct tirol_fp_state`, `tirol_fpsimd_enable_el0`, `tirol_fpsimd_set_fpen`,
`tirol_fpsimd_get_fpen`, `tirol_fpsimd_save`, `tirol_fpsimd_restore`. This is for
C test kernels such as C05's `harness/kernel.c`.

All routines run at EL1 and touch only x0–x2 and the FP/SIMD registers; no stack.

### Integration (no change to kernel/traps needed)

A07's trap entry saves only general registers, and kernel Rust is softfloat, so
between a trap and its `eret` the FP/SIMD file still holds the task's values. The
supervisor keeps them safe by wrapping its callbacks:

```rust
fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    unsafe { tirol_fpsimd::arch::preserve(task_fp(), |_| serve(frame, imm)) }
}
// before the first run_user of a task:
unsafe { tirol_fpsimd::arch::start_task(task_fp()) };
```

F03 replaces `preserve` with `save(outgoing)` / `restore(incoming)` at a switch.

## QEMU harness (`qemu/`)

Tiny EL1 kernel (MMU off, QEMU `virt-8.2`, TCG, `-cpu max`, 1 vCPU) on A07's real
vectors and `run_user`. Every callback is wrapped in `preserve`, and inside it the trap
path overwrites all 32 V registers with `0xa5…` and zeroes FPCR/FPSR (`fpq_scribble`),
standing in for kernel code or another task that uses FP/SIMD. Expected transcript:
`qemu/expect/pass.txt`; vector file: `vectors/b08-v0.json`.

| Case | Shows |
|---|---|
| `regs_p0`, `regs_p1` | EL0 loads all 32 V registers, FPCR and FPSR from a pattern, traps (kernel checks `save` captured exactly that), stores them back and traps again: `KEPT all 34`. Two patterns, different FPCR/FPSR. |
| `c_main` | `qemu/user/main.c`, freestanding C built by clang `-O2`: scalar double sum, `float x4` vector loop, int and double vectors, FPCR round-toward-zero, FPSR inexact flag, with a `getpid`/`write` trap inside every step. The syscall asm does not clobber V registers, so the compiler keeps live values in them across traps. Self-checks against trap-free reference code and constants (checked independently in Python); exits 37. |
| `fpen_el1_only` | Same probe with FPEN = 0b01: ends `Unsupported(FpSimd)` at the first FP instruction (C05's `neg_fp_disabled` situation). |

### Negative controls (`check.sh --qemu`, each must fail against `pass.txt` with its signature)

| Feature | Weakens | Signature |
|---|---|---|
| `break-v13` | `tirol_fpsimd_restore` skips V13 | `FPQ LOST v13` |
| `no-preserve` | trap path scribbles without save/restore | `SAVE BAD v0`, `LOST v0`, C main `status=1`, `Exit(1)` |

`no-preserve` also proves the compiled C program depends on preservation: its FP results
go wrong without it.

## Limits

- One task: `preserve` restores the same task it saved. Thread switching is F03's.
- Eager save/restore on every trap (528 bytes each way). Lazy switching (trap on first
  use with FPEN = 0b01) is a later optimisation, not needed for correctness.
- SVE/SME not handled: CPACR_EL1.ZEN/SMEN stay 0, so those instructions trap.
- FP exception traps (FPCR trap-enable bits) are not implemented by QEMU `-cpu max`;
  EC 0x2C is reported as `Unsupported(FpSimd)` by A07.
- C05's compiled `main` (PR #41, `runtime/start/fixtures/prog.c`) runs through C05's
  own Mach-O startup; that end-to-end run belongs to C05/integration once both merge.
  C05's C harness can link `src/fpsimd.S` today. Here the positive case is an original
  C program with the same kinds of FP/SIMD work.
- MMU off: EL0 runs from physical RAM (Device memory), hence `-mstrict-align`. Memory
  protection with FP/SIMD is B03's territory.

## Sources

Arm Architecture Reference Manual for A-profile (DDI 0487): CPACR_EL1.FPEN, FPCR,
FPSR, SIMD&FP load/store pair, ESR_EL1 EC 0x07. QEMU virt memory map. Original code,
generated with Claude via OpenComputer; Apache-2.0 (root `LICENSE`, A11 decision 1).
