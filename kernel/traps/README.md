# kernel/traps (A07)

AArch64 trap frame, exception vectors, entry/return assembly, EL0 entry and a
host-tested syndrome classifier. No dependencies. Original code.

## Run

```sh
kernel/traps/check.sh          # fmt, 13 host tests, object inspection, 3 assembler negatives
kernel/traps/check.sh --qemu   # plus 3 QEMU probe runs (needs qemu-system-aarch64 with virt-8.2)
```

## Interface (contract v0, A07 row)

- `TrapFrame`: `repr(C, align(16))`, 34 u64 words: x0..x30, sp_el0, elr_el1, spsr_el1 (272 bytes).
- `ExceptionInfo`: ESR_EL1, FAR_EL1, vector slot, SP at entry. Separate from the frame;
  the entry path stores it right after the frame in `TrapContext` (304 bytes, 16-aligned).
- Offsets are Rust constants, asserted with `offset_of!`, passed into `entry.S` as
  `global_asm!` operands, checked there against literals with `.if`/`.error`, and
  exported as absolute symbols `tirol_trap_off_*` for `llvm-nm`.
- `classify(vector, esr) -> Class`: `UserSvc(imm)`, `UserFault(Fault)`,
  `Unsupported(..)`, `KernelPanic(reason)`. Anything from the current-EL vectors is a
  kernel panic, including `svc` at EL1.
- `handle(ctx, &mut impl Supervisor) -> Outcome` with `Outcome` =
  `Resume | Exit(i32) | Fault(..) | Unsupported(..) | KernelPanic`. A resume is refused
  (panic `BadResume`) unless the frame still erets to EL0t and only NZCV changed.
- Bare metal (`arch`): `install_vectors()`, `set_supervisor(&'static Callbacks)`,
  `unsafe run_user(&mut TrapFrame) -> Result<Outcome, EnterError>`. `run_user` checks
  EL1, SPSel=1, VBAR and SPSR, erets, and returns when a trap ends the run, with the
  final user registers written back. Resume never leaves the assembly. `KernelPanic`
  calls the supervisor's panic hook once and halts the CPU (a nested kernel exception
  halts without calling it again).

## EL0 probe and sentinels (for B03)

`probe::PROBE_WORDS` (16 words, position independent) is also assembled from
mnemonics as `tirol_el0_probe`; `check.sh` checks both encodings are identical.
`vectors/a07-v0.json` holds the words, entry offsets, the 31 register sentinels,
the SP_EL0 sentinel and the expected trap sequence per case. Entries: `0x00` round
trip (svc 0x10/0x11/0x12 checks, supervisor writes x0 and C, ends in `udf #7`),
`0x20` exit 37 via `svc #0x80` with x16=1, `0x30` `brk #0x42`, `0x38` `ldr x1,[x0]`
for a guard-page read (B03 maps it; here x0 is an odd RAM address).

## QEMU probe (`qemu/`)

A separate tiny kernel that boots at EL1 with the MMU off, runs the probe through the
real vectors and prints `TRAPQ` lines, then takes a deliberate EL1 exception that must
reach the panic hook. `qemu/expect/*.txt` are the exact expected transcripts:
`pass`, `break-restore` (negative control: the restore path zeroes x7, so the
round-trip check must report it) and `el1-svc` (EL1 `svc #0x80` must panic, never be
treated as a syscall). This is trap-layer evidence only; integrated success is B03's.

## Limits

- MMU off: user/privileged page checks, execute-never stack and guard faults need
  B01 and run in B03. No FP/SIMD context (EL0 FP traps report `Unsupported(FpSimd)`
  once CPACR traps are set by the integrator). No IRQs: any async exception panics.
- Single vCPU. The supervisor pointer is the only shared state (atomic).
- `Outcome` is encoded in a u64 between assembly and Rust (tag in bits 7:0); `decode`
  is strict.

## Sources

Arm Architecture Reference Manual for A-profile (DDI 0487): vector table layout,
ESR_EL1 EC/ISS/DFSC, SPSR_EL1.M, ELR after SVC, ERET. Written for Tirol; no external
code. Generated with Claude via OpenComputer; original work under Apache-2.0 (root `LICENSE`, A11 decision 1).
