# kernel/threads (F03)

Scheduling and thread state for one process on one vCPU: timer preemption,
ulock-style wait/wake, park permits, join/detach, deferred cancellation, exit
and zombies, process teardown with a resource-release ledger, and the per-thread
integer, FP/SIMD and TLS register state that a context switch moves.

B05 tasks are joined in `b05/` (host tests, plus an MMU-on QEMU guest in
`b05/qemu/`). The EL0 IRQ path is still stubbed here,
because A07 does not yet deliver EL0 timer IRQs (see Stubs).

## Layout

| Path | What |
|---|---|
| `src/sched.rs` | `Scheduler<C, N>`: the whole policy, architecture-free. Generation-checked `Tid`, FIFO run queue, quantum preemption, `ulock_wait/wake`, `park/unpark`, `join/detach/cancel/testcancel/exit`, `teardown`, `check()` invariants. |
| `src/state.rs` | `ThreadContext` = contract v0 `TrapFrame` (A07) + `FpState` (V0..V31, FPCR, FPSR) + `TlsState` (TPIDR_EL0, TPIDRRO_EL0). Layout asserted. |
| `src/arch.rs` | AArch64 save/restore of FP/SIMD and TLS, CPACR enable. Built only for `aarch64-unknown-none*`. |
| `src/explore.rs`, `src/bin/explore.rs` | Deterministic host schedule explorer (below). |
| `vectors/f03-explore-v0.json` | Explorer output at bound 4; `check.sh` requires an exact match. |
| `mutants.py` | 12 scheduler mutants; each must fail the unit tests or the explorer. |
| `qemu/` | Standalone harness kernel: the real scheduler and switch at EL1 with EL0 threads under GICv3 timer preemption. Not the Tirol kernel. |
| `b05/` | F03 joined to B05 tasks: glue (`map_thread_stack`, `unmap_thread_stack`, ulock copy-in, teardown), host tests, glue mutants. |
| `b05/qemu/` | MMU-on guest: a B05 task on B01 tables under A07 `run_user`, with a real second thread stack and guard. |
| `stubs/vectors.S` | STUB vector table that takes EL0 IRQs. |

Kernel Rust never touches FP registers (softfloat target), so a thread's
FP/SIMD state stays live in the registers until the next switch saves it.

## Explorer

Each scenario is a small program per thread (store, wait-while, wake, spawn,
join, cancel, park, exit, fault, ...). The explorer runs it against the real
`Scheduler`, treating every timer tick as a choice point (preempt or not), and
enumerates all schedules with at most `--bound` preemptions (depth-first,
CHESS-style). Each schedule is checked for the expected outcome, final memory,
scheduler invariants after every step, a per-thread TLS check on every load,
and a clean release ledger. A failing schedule is printed as a decision string
that `replay` reproduces exactly. Scenarios also declare interleavings that
must occur (for example wake-before-wait returning `Again`, cancel
interrupting a blocked wait), so a scenario cannot pass by never reaching the
case it is about.

```sh
cargo run --features std --bin explore -- --bound 4 --expect vectors/f03-explore-v0.json
```

## QEMU harness

`qemu/` boots on QEMU `virt` (GICv3, 1 vCPU, TCG) and runs eight cases as
separate processes, each ending with teardown and a ledger line:
`preserve` (3 workers under a 32 µs timer, every register checked every
iteration), `handoff` (300 ulock round trips), `wake_before_wait` (ulock
`Again` and a park permit, timer off), `cancel` (blocked target interrupted;
deferred cancel seen at `testcancel`; second join `NoThread`), `capacity`
(`Full` with the stack rolled back), `teardown_on_fault` (blocked and parked
threads reaped after another thread faults), `last_thread_exit` (detached
thread outlives main) and `deadlock`.

Harness calls are harness-only (`svc #0`, selector in x16), not Darwin
numbers; mapping Darwin `bsdthread_*`, `__ulock_*` and `__pthread_*` calls
belongs to kernel/bsd (proposed child ticket).

Negative controls are cargo features of the harness: `break-gpr` (corrupt x19
on resume), `break-fp` (skip FP/SIMD restore), `break-tls` (skip TLS restore).
Each must fail `preserve` with its class (100, 200, 300).

`qemu/planted.py` plants one bug per scenario in a temporary copy (the shipped
code has no bug hooks) and requires the transcript's first difference to fall
in that scenario: FP not saved on switch (`preserve`), wake wakes nobody
(`handoff`), unpark leaves no permit (`wake_before_wait`), cancel does not
interrupt a blocked thread (`cancel`), failed spawn keeps its stack
(`capacity`), a fault kills only the faulting thread (`teardown_on_fault`),
detach frees a live thread (`last_thread_exit`), all-blocked reported as a
normal exit (`deadlock`).

## Check

```sh
./check.sh                  # fmt, clippy, tests, explorer vector, builds
./check.sh --qemu           # + harness: 10 wall-clock runs, 1 icount run, 3 negatives, 8 planted bugs;
                            #   b05 guest: pass transcript + 2 negatives (leak-frame, overlap-stack)
./check.sh --qemu --mutants # + 12 scheduler mutants
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, and
`qemu-system-aarch64` for `--qemu`.

## B05 integration

`b05/` is a host crate joining F03 to a real B05 task (`kernel/tasks`);
`b05/run.sh`, run by `check.sh`, covers:

- glue tests: the first thread is the launch frame unchanged (x0 challenge,
  x1 = 16, SP, PC); ulock compares read through A06 `copy_in` (text,
  challenge and stack words compare; guard page, null page, unmapped, out of
  window and kernel addresses fault without blocking or eating a pending
  cancel; misaligned is refused); process end reaps blocked, parked, zombie
  and runnable threads and drains their resources before `Task::exit`, all
  frames come back and the ASID relaunches;
- second thread stacks (F03-2, on B05-1 `Task::space_mut` + `Backend::unmap`):
  `map_thread_stack` maps one RW stack page below `top` and a guard page
  under it; `unmap_thread_stack` returns both when the thread's resources
  are released (the first thread's stack belongs to the task and is left
  alone). Tests: a second stack is its own frame, its guard faults, and the
  frames come back; an overlapping or misaligned stack is refused without
  a leak;
- 7 glue mutants, all must be killed.

`b05/qemu/` runs the same glue for real (`check.sh --qemu`): MMU on (B01
kernel map in TTBR1, the task's B01 tables in TTBR0), a one-page Mach-O
launched by B05, EL0 entered through A07 `run_user`, and harness-only SVCs
(`src/user.S`) for spawn/join/exit/report. Cases, each on a fresh task:
`second_stack` (the worker fills and reads back its whole page; the kernel
walks the hardware tables: its own U-RW frame, guard missing),
`guard` (a store below the stack faults at the guard page), `overlap`
(spawns onto the live second stack, the task's stack and B05's guard are
refused with no frame or table allocated) and `stale` (a load from a released
stack faults). After each case: teardown, every stack released, no leaked
frame, then `Task::exit`: 0 frames, 0 tables, 0 spaces. Negatives, each must
be caught: `leak-frame` (release unmaps the guard but keeps the stack frame)
and `overlap-stack` (an already-mapped range is handed out as a new stack).

## Stubs

| Stub | Replaced by |
|---|---|
| `stubs/vectors.S`: vector table and entry that deliver EL0 IRQs to the handler and let it rewrite the frame | A07 (`kernel/traps`) IRQ classification + B03 (`integration/el0`) |
| Harness-only call numbers and `Resources { stack, tls }` in `qemu/` | kernel/bsd Darwin mapping (child ticket), B05 (`kernel/tasks`) task/VM ownership |

## Limits

- One vCPU only. No SMP, IPIs or migration.
- The `qemu/` harness runs with the MMU off: there is no user/kernel
  isolation, and the kernel reads the ulock word directly. The copy-in
  compare (`user::ulock_wait_user`) is proven on the host against B05/A06
  only. The MMU-on `b05/qemu/` guest covers thread stacks, not preemption
  (no timer there).
- No priorities, signals, or timeouts on waits.
- The harness proves state preservation for the registers the worker uses
  (x2..x30 less x16/x17/x20, V0..V31, FPCR, FPSR, TPIDR_EL0, TPIDRRO_EL0, SP).
  SVE/SME state is not handled: CPACR_EL1.ZEN/SMEN stay 0, so those
  instructions trap and end the process.
