# kernel/traps (A07, A07-1)

AArch64 trap frame, exception vectors, entry/return assembly, EL0 entry and a
host-tested syndrome classifier. No dependencies. Original code.

## Run

```sh
kernel/traps/check.sh          # fmt, 13 host tests, object inspection, 3 assembler negatives
kernel/traps/check.sh --qemu   # plus 3 QEMU probe runs (needs qemu-system-aarch64 with virt-8.2)
kernel/traps/f03/run.sh        # A07-1: F03's harness and check.sh --qemu on these vectors, + 2 negatives
```

## Interface (contract v0, A07 row)

- `TrapFrame`: `repr(C, align(16))`, 34 u64 words: x0..x30, sp_el0, elr_el1, spsr_el1 (272 bytes).
- `ExceptionInfo`: ESR_EL1, FAR_EL1, vector slot, SP at entry. Separate from the frame;
  the entry path stores it right after the frame in `TrapContext` (304 bytes, 16-aligned).
- Offsets are Rust constants, asserted with `offset_of!`, passed into `entry.S` as
  `global_asm!` operands, checked there against literals with `.if`/`.error`, and
  exported as absolute symbols `tirol_trap_off_*` for `llvm-nm`.
- `classify(vector, esr) -> Class`: `UserSvc(imm)`, `UserFault(Fault)`,
  `UserIrq`, `Unsupported(..)`, `KernelPanic(reason)`. Anything from the current-EL
  vectors is a kernel panic, including `svc` and IRQs at EL1.
- `handle(ctx, &mut impl Supervisor) -> Outcome` with `Outcome` =
  `Resume | Exit(i32) | Fault(..) | Unsupported(..) | KernelPanic`. A resume is refused
  (panic `BadResume`) unless the frame still erets to EL0t and only NZCV changed.
- EL0 IRQs (A07-1, vector slot 9): `handle_with(ctx, sup, &mut impl IrqController)`
  acknowledges (`ack() -> INTID`), calls `Supervisor::user_irq(&mut frame, intid)`, then
  ends it (`eoi`). The hook may replace the whole frame (context switch); `Resume` is
  checked like any resume (EL0t, only NZCV changed in SPSR), and a terminal outcome ends
  `run_user`. INTIDs 1020..=1023 resume without the hook or an EOI. No hook:
  `Unsupported(Irq(intid))`; no controller (plain `handle`): `Unsupported(Irq(1023))`.
- Bare metal (`arch`): `install_vectors()`, `set_supervisor(&'static Callbacks)`,
  `set_irq_hook(fn(&mut TrapFrame, u32) -> Outcome)`, `Gicv3` (ICC_IAR1_EL1 /
  ICC_EOIR1_EL1; whoever configures the GIC sets ICC_SRE_EL1.SRE),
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

## F03 on these vectors (`f03/`, A07-1)

`f03/threads-qemu.patch` swaps F03's QEMU harness (`kernel/threads/qemu`) from
`kernel/threads/stubs/vectors.S` to A07: `install_vectors`, `set_supervisor` (SVCs and
faults), `set_irq_hook` (timer tick, pick, save/load `ThreadContext`) and a `run_user`
loop. It also moves `qemu/planted.py`'s teardown pattern to the new fault callback.
`f03/run.sh` applies it to a temporary copy of `kernel/`, checks the ELF links
`tirol_trap_vectors` and not the stub, runs F03's own `check.sh --qemu` there (skip with `--no-f03-check`), replays the
pass transcript under `-icount`, and
builds two negatives (also under `-icount`, so deterministic) through cargo features of this crate that must fail F03's
`preserve` case: `break-irq-hook` (hook never called: the timer is never re-armed and
preserve never finishes) and `break-irq-frame` (the hook's frame is dropped before
eret: FP/TLS of the next thread with the GPRs of the last, preserve ends with the wrong exit or too few in-loop preemptions).
F03's owner applies the patch and deletes the stub; this tree never edits
`kernel/threads`.

## Limits

- MMU off: user/privileged page checks, execute-never stack and guard faults need
  B01 and run in B03. No FP/SIMD context (EL0 FP traps report `Unsupported(FpSimd)`
  once CPACR traps are set by the integrator). Only EL0 AArch64 IRQs are routed; FIQ,
  SError and any exception-level-1 IRQ panic. No nesting: the kernel runs with IRQs masked.
- Single vCPU. The supervisor and IRQ hook pointers are the only shared state (atomic).
- The entry assembles at every opt-level (the probe size check is an `.org`, since a label
  difference is not absolute for `.if` in optimised builds); `check.sh` builds release too.
- `Outcome` is encoded in a u64 between assembly and Rust (tag in bits 7:0); `decode`
  is strict.

## Sources

Arm Architecture Reference Manual for A-profile (DDI 0487): vector table layout,
ESR_EL1 EC/ISS/DFSC, SPSR_EL1.M, ELR after SVC, ERET. Written for Tirol; no external
code. Generated with Claude via OpenComputer; original work under Apache-2.0 (root `LICENSE`, A11 decision 1).
