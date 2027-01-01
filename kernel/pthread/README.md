# K01: pthread kernel support (`kernel/pthread`)

The kernel side of Darwin arm64 threads: the calls libpthread and libdispatch
make, served over the F03 scheduler (`kernel/threads`) and F04-shaped ports, with a seeded host model
that runs multi-threaded programs through them.

| Call | # | Served as |
|---|---|---|
| `bsdthread_register` | 366 | Once per process. Reads the packed registration struct (version must equal its size), clamps offsets to the `pthread_t`, copies out default `main_qos` = `0x8ff` and zero stack hint and mutex policy and returns features `0x4000001f` (DISPATCHFUNC plus everything libpthread requires). |
| `bsdthread_create` | 360 | `PTHREAD_START_CUSTOM` only (libpthread always sets it). New thread: pc = threadstart, `x0` pthread, `x1` thread port, `x2` func, `x3` arg, `x4` stack, `x5` flags, sp = stack, TPIDRRO_EL0 = pthread + tsd_offset, port written to the `mach_thread_self` TSD slot. Returns the pthread. |
| `bsdthread_terminate` | 361 | Frees the stack (or the kernel-made workqueue mapping), drops the port, ends the thread. |
| `thread_selfid` | 372 | The F03 thread id (nonzero, not reused). |
| `ulock_wait`, `ulock_wait2` | 515, 544 | `UL_COMPARE_AND_WAIT`, `UL_COMPARE_AND_WAIT64`, `UL_UNFAIR_LOCK`. Timeout units are microseconds (515) and nanoseconds (544). Zero waits indefinitely. Expiry gives ETIMEDOUT. Compare and block are one step. Returns the count of other waiters; a changed value returns at once; EDOM on an opcode clash; EOWNERDEAD when an unfair lock names no thread; `ULF_NO_ERRNO` gives `-errno`. |
| `ulock_wake` | 516 | Oldest waiter first; `ULF_WAKE_ALL`; `ULF_WAKE_THREAD` is unsupported until F03 has a targeted wake. ENOENT with no waiters. Each woken waiter returns the waiters still left. |
| `__semwait_signal` | 334 | Wait on a condition semaphore, optionally signaling a mutex semaphore in the same call. Untimed or relative/absolute seconds and nanoseconds. |
| `__pthread_markcancel`, `__pthread_canceled` | 332, 333 | Mark a thread by port, interrupt an enabled blocked waiter with EINTR. Actions 0/1/2 consume a pending mark, enable or disable cancellation. |
| `bsdthread_ctl` | 478 | SET_SELF records QoS and fixed/timeshare policy. Voucher is a no-op. GET_QOS reads effective priority. Resource-keyed OVERRIDE_START/END, self RESET, MAX_PARALLELISM = 1. |
| `workq_open` | 367 | After register. |
| `workq_kernreturn` | 368 | `QUEUE_NEWSPISUPP`, `QUEUE_REQTHREADS`, `THREAD_RETURN`, `SHOULD_NARROW` (never narrows), `SET_EVENT_MANAGER_PRIORITY` (recorded). |

**First thread-request policy.** Up to 16 FIFO batches preserve the requested priority
across worker reuse (EAGAIN when full). A zero priority inherits the caller's
effective QoS. Compact priorities become tier numbers in x4. A
request goes to an idle workqueue thread first (unparked with
`WQ_FLAG_THREAD_REUSE`), else to a new one while the pool is under its cap
(default 4), else it waits until a thread calls `THREAD_RETURN`, which reuses
that thread at once. With nothing pending a returning thread parks. New
threads get a guard page plus a 512 KiB stack plus the `pthread_t` in one
mapping; the upcall is libpthread's: `x0` self, `x1` port, `x2` stack bottom,
`x3`/`x5` no kevents, `x4` flags (NEWSPI, PRIO_QOS, TSD_BASE_SET, REUSE).

**Unsupported**, reported as contract v0 says (ENOSYS, C=1, and
`Outcome::Unsupported(what)` for the `T0 UNSUPPORTED <launch> <what>` line):
`pthread_kill`, `pthread_sigmask`, `disable_threadsignal`,
and the paths
`bsdthread_suspended`, `bsdthread_terminate_sem`, `ulock_wake_thread`, `ulock_shared`, `workq_reqthreads2`,
`workq_kevent_return`, `workq_workloop_return`, `workq_setup_dispatch`.
`os_sync_wait_on_address` is libSystem over `ulock_wait2`, so it needs no
call of its own.

K01 owns 64 wait records, 64 thread policies and 64 overrides per process.
F03 owns FIFO enqueue and wake. Under masked interrupts, wake removes
the corresponding record, while tick and markcancel claim the record and
use F03's interrupt of a blocked thread. F03 consumes its cancellation at
once. Only the winner writes the saved frame. Pass a `Clock` in `Env` and
call `Process::tick` at timer preemption and while idle with a pending
`next_deadline`. The standalone clock treats ULF_DEADLINE as absolute in
its monotonic domain after unit conversion.

## Layout

- `src/abi.rs` numbers, flags, layouts, errno.
- `src/env.rs` what K01 needs from F03 (`Threads`), F04 (`Ports`) and A06/B01 (`UserMem`, `Vm`).
- `src/process.rs` per-process state and the calls: `Process::dispatch(env, frame) -> Outcome`.
- `src/threads.rs` `F03Threads`: `Threads` over the F03 `Scheduler`.
- `src/stubs/` the F04 ports stand-in (see Stubs).
- `src/model.rs`, `src/bin/model.rs` the seeded host model (feature `std`).
- `src/tests.rs` per-call tests: served path and refusals for each call.
- `qemu/` a standalone QEMU guest that runs an EL0 program through `Process::dispatch` (see below).
- `vectors/` expected transcripts and `k01-v0.json` (calls, features, scenarios, hashes).

Without `std` the crate is `no_std` and builds for `aarch64-unknown-none-softfloat`.

## The model

User programs are written in a tiny load/store ISA whose entire thread state
is the A07 `TrapFrame` (x0..x30, sp, pc in ELR, C in SPSR). `Svc` traps as
`svc #0x80` does, so a woken waiter, a new thread or a reused workqueue thread
runs only from what the kernel put in its frame. Every instruction is one
atomic step and the scheduler preempts after any step with probability 1/k,
k in 2..=33 drawn from the seed.

- `pthread8`: 8 threads created with `bsdthread_create`. Each stores
  `0xa000+i` in TSD slot 10 through TPIDRRO_EL0, adds 1 to a shared counter
  50 times under an os_unfair_lock-style mutex (`UL_UNFAIR_LOCK`, owner
  port in the word, bit 0 cleared for waiters), then waits on a condition
  variable (`UL_COMPARE_AND_WAIT` on a sequence word) for its turn and
  prints its line. Main joins each through an exit gate word
  (`ulock_wait`/`ulock_wake` with `ULF_WAKE_ALL`), prints the counter and its
  own TSD. Threads then `bsdthread_terminate`; the model checks no thread or
  port is left.
- `timed` checks timeout, relative semwait, QoS readback and both sides of
  a wake racing expiry. The seeded virtual clock advances at instruction
  boundaries and jumps to the next deadline when idle.
- `cancel` observes a blocked peer before marking it. A fallback deadline
  makes a missed interrupt fail by name. Both probes also run in each
  QEMU seed before the original pthread8 workload.
- `workq`: `workq_open`, six `REQTHREADS` against a pool of four; each
  upcall counts a job under the mutex, wakes main and `THREAD_RETURN`s.
  Checks: nothing pending, pool within its cap, all threads idle.

Output must equal `vectors/<scenario>.expected` on every seed. Every seed
blocks (about 2,500 ulock blocks per pthread8 run), so the waits are real.

**Negative control**: feature `drop-waiter` makes `ulock_wake` report
success and wake nobody. The runner then finds every thread blocked and
prints `RESULT timeout` (exit 2), never `pass`.

## The QEMU guest

`qemu/` is a standalone kernel image (modelled on `kernel/traps/qemu`, MMU
off, one vCPU) that runs real AArch64 EL0 code through the A07 trap vectors.
The program (`qemu/src/user.rs`) builds `pthread8` from raw `svc #0x80`
calls only: `bsdthread_register` with a registration struct, 8 ×
`bsdthread_create` with its own stacks, a thread-start routine that checks
TPIDRRO_EL0 and the port in the `mach_thread_self` slot, an os_unfair_lock
style mutex (owner = thread port, `UL_UNFAIR_LOCK`), a condition variable and
join gates on `UL_COMPARE_AND_WAIT`, TSD read with `mrs tpidrro_el0`, and
`bsdthread_terminate`. The counter increment yields inside the critical
section, so a broken mutex shows up as a wrong count.

The guest switches on SVC and GICv3 physical timer interrupts. On a switch it saves the live
frame in its F03 `ThreadContext`, loads the next one and sets TPIDRRO_EL0
before `eret`. It runs the program for seeds 0..99 in one boot; each seed
picks a preemption rate (after any call with probability 1/k, k in 2..=33)
and takes a `swtch_pri` yield half the time. `write` and `exit` are served by
the guest itself, along with a waiter-count probe to order cancellation.
Even seeds spin at EL0 until the timer schedules the expired peer. With
no runnable thread and a deadline the kernel uses WFI and ticks at EL1. `qemu/run.py` requires every seed's transcript to
equal `vectors/pthread8.expected` and reports `RESULT timeout` (exit 2) when
a drop-waiter or never-expire guest remains blocked for the full observation
window after its specific marker. The ignore-markcancel guest must fail
with `FAIL cancel expected EINTR`. The host runs both mutants too.

## Commands

```sh
kernel/pthread/check.sh                         # everything below; CHECK PASS
cargo test --features std                       # per-call tests
cargo run --release --features std --bin model -- pthread8 --seeds 100 --expect vectors/pthread8.expected
cargo run --release --features std,drop-waiter --bin model -- pthread8 --seeds 100   # RESULT timeout, exit 2
T=aarch64-unknown-none-softfloat
cargo build --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
python3 qemu/run.py build/qemu/$T/debug/tirol-pthread-qemu --expect vectors/pthread8.expected   # RESULT pass
cargo build --manifest-path qemu/Cargo.toml --features drop-waiter --target $T --target-dir build/qemu-neg
python3 qemu/run.py build/qemu-neg/$T/debug/tirol-pthread-qemu --expect vectors/pthread8.expected --expect-drop --timeout 15   # RESULT timeout, exit 2
```

The QEMU control requires a matching BEGIN and a kernel marker emitted only
after a wake was dropped and every live thread blocked. Its observation window
starts at that marker. Early exit, launch failure and silent hangs fail.

Runner exit codes: 0 pass, 1 fail, 2 timeout, 3 unsupported; the worst wins.

## Claim boundary

Passing here means the K01 calls behave as described on the real F03
scheduler and the F04 ports stand-in, driven by model programs through real trap frames on the host and
by an EL0 AArch64 program under QEMU through the real A07 vectors. It does not
mean a Mac-built binary runs: that gate ("a Mac-built C program with 8
pthreads ... matches the Mac output over 100 seeded runs") is **blocked** on
dyld/libSystem loading (no Mach-O program can start on Tirol yet) and on a
Mac reference output (no Mac in CI). The `pthread8` program follows the same
shape so the gate can reuse its expected transcript once both exist.

## Stubs

Threads run on the real F03 scheduler through `src/threads.rs`. Each K01
thread is detached at spawn (Darwin joins in user space); its frame and
TPIDRRO_EL0 live in the F03 `ThreadContext`. Two gaps in F03 v0 are handled
here and reported, not faked. **Needs from F03**:

- A targeted wake. Without it `ULF_WAKE_THREAD` returns ENOSYS as
  `ulock_wake_thread`; libpthread uses it only as a hint.
- Removal of a thread that never ran. On a failed `bsdthread_create` the
  adapter marks the slot and F03 ends it the next time it is picked, before
  any user instruction; until then the slot stays taken.


Semaphore names are process-local nonzero u32 keys with up to 64 stored
signal counts. `Process::signal` is the hook for a future Mach provider.
There is no port-right validation or cross-process signaling. Absolute
semaphore time uses Clock::wall_ns, which defaults to the monotonic epoch
in these harnesses.

F04 (`kernel/mach`) is on main, but K01 still uses `src/stubs/ports.rs`: one
reference-counted name per thread, shaped like Mach names (`n << 8 | 3`).
Swapping in F04 thread ports is a follow-up; `process.rs` does not change.

Main-thread setup (its `pthread_t`, TSD base and port) is done by the model
and by the QEMU guest kernel, standing in for dyld/libpthread init and the
`thread_set_tsd_base` call, which are not K01.

## Limits

- No shared (cross-process) ulocks, kevent or workloop upcalls (K04),
  suspended create, no terminate-with-semaphore.
- QoS and fixed policy are recorded. The single-vCPU scheduler remains FIFO.
- A woken waiter's return value is the waiter count at wake time.
- The QEMU guest runs
  with the MMU off (EL0 can reach all RAM) and uses the ports stub, not F04.
  It is K01 evidence, not the Tirol kernel.
