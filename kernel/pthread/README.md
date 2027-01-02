# K01: pthread kernel support (`kernel/pthread`)

The kernel side of Darwin arm64 threads: the calls libpthread and libdispatch
make, served over the F03 scheduler (`kernel/threads`) and F04-shaped ports, with a seeded host model
that runs multi-threaded programs through them.

| Call | # | Served as |
|---|---|---|
| `bsdthread_register` | 366 | Once per process. Reads the packed registration struct (version must equal its size), clamps offsets to the `pthread_t`, copies out `main_qos`/`stack_addr_hint`/`mutex_default_policy` = 0 and returns features `0x4000001f` (DISPATCHFUNC plus everything libpthread requires). |
| `bsdthread_create` | 360 | `PTHREAD_START_CUSTOM` only (libpthread always sets it). New thread: pc = threadstart, `x0` pthread, `x1` thread port, `x2` func, `x3` arg, `x4` stack, `x5` flags, sp = stack, TPIDRRO_EL0 = pthread + tsd_offset, port written to the `mach_thread_self` TSD slot. Returns the pthread. |
| `bsdthread_terminate` | 361 | Frees the stack (or the kernel-made workqueue mapping), drops the port, ends the thread. |
| `thread_selfid` | 372 | The F03 thread id (nonzero, not reused). |
| `ulock_wait`, `ulock_wait2` | 515, 544 | `UL_COMPARE_AND_WAIT`, `UL_COMPARE_AND_WAIT64`, `UL_UNFAIR_LOCK`. Compare and block are one step. Returns the count of other waiters; a changed value returns at once; EDOM on an opcode clash; EOWNERDEAD when an unfair lock names no thread; `ULF_NO_ERRNO` gives `-errno`. |
| `ulock_wake` | 516 | Oldest waiter first; `ULF_WAKE_ALL`; `ULF_WAKE_THREAD` is unsupported until F03 has a targeted wake. ENOENT with no waiters. Each woken waiter returns the waiters still left. |
| `workq_open` | 367 | After register. |
| `workq_kernreturn` | 368 | `QUEUE_NEWSPISUPP`, `QUEUE_REQTHREADS`, `THREAD_RETURN`, `SHOULD_NARROW` (never narrows), `SET_EVENT_MANAGER_PRIORITY` (recorded), `SETUP_DISPATCH` (v2). |

**First thread-request policy.** The pool counts outstanding requests
and keeps one priority for the batch. Mixed priorities queued concurrently
behind a full pool are not supported reliably. C05 allows the active worker to
queue one follow-up for its own return. Further requests cannot overwrite
that priority. A request goes to an idle workqueue thread first (unparked with
`WQ_FLAG_THREAD_REUSE`), else to a new one while the pool is under its cap
(default 4), else it waits until a thread calls `THREAD_RETURN`, which reuses
that thread at once. With nothing pending a returning thread parks. New
threads get a guard page plus a 512 KiB stack plus the `pthread_t` in one
mapping; the upcall is libpthread's: `x0` self, `x1` port, `x2` stack bottom,
`x3`/`x5` no kevents, `x4` flags (NEWSPI, PRIO_QOS, TSD_BASE_SET, REUSE).

**Root selection.** Request x3 is a packed pthread priority. XNU
45136fd1 bsd/pthread/{priority_private.h,pthread_workqueue.c,workqueue_syscalls.h}
defines the class bits and the separate overcommit flag. The worker's x4
needs the one-based index of the first valid class bit. Libpthread
795d382b src/pthread.c:2337–2359 reconstructs a priority with relative
priority zero. Libdispatch 23f70bf5 src/queue.c:6783–6790 and
src/inline_internal.h:1987–2000 select the root by class and overcommit.
For example, 0x040008ff gives x4 = 0x244004 on a fresh TSD worker and
0x264004 on reuse. The old 0x2448ff yielded no valid QoS and drained
Darling's manager root. Preserve that zero-class route for the explicit
0x02000000 manager request only. No CPU scheduler policy is implied.

**Unsupported**, reported as contract v0 says (ENOSYS, C=1, and
`Outcome::Unsupported(what)` for the `T0 UNSUPPORTED <launch> <what>` line):
`bsdthread_ctl`, `pthread_kill`, `pthread_sigmask`, `disable_threadsignal`,
`pthread_markcancel`, `pthread_canceled`, `semwait_signal`, and the paths
`bsdthread_suspended`, `bsdthread_terminate_sem`, `ulock_wake_thread`, `ulock_timeout` (only when
the wait would block), `ulock_shared`, `workq_reqthreads2`,
`workq_kevent_return`, `workq_workloop_return`.

After pthread registration, operation 0x400 stores the serial and label
offsets from a 24-byte version 2 record with zero flags. The signed
HIToolbox probe passed offsets 64 and 0. The kernel copies values only
and starts no worker. Identical repeats succeed. Conflicting repeats
return EBUSY, invalid headers or sizes EINVAL, and unreadable records
EFAULT. The EL0 test checks a truncated record followed by two valid
calls before creating the eight threads.
`os_sync_wait_on_address` is libSystem over `ulock_wait2`, so it needs no
call of its own; timed waits are refused until F03 has timeouts.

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

The guest kernel switches threads inside the SVC handler: it saves the live
frame in its F03 `ThreadContext`, loads the next one and sets TPIDRRO_EL0
before `eret`. It runs the program for seeds 0..99 in one boot; each seed
picks a preemption rate (after any call with probability 1/k, k in 2..=33)
and takes a `swtch_pri` yield half the time. `write` and `exit` are served by
the guest itself (not K01). When every thread is blocked it hangs, as a
deadlocked process would. `qemu/run.py` requires every seed's transcript to
equal `vectors/pthread8.expected` and reports `RESULT timeout` (exit 2) when
the drop-waiter guest remains blocked for the full observation window.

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
- Timed waits (later, for `ulock_timeout`).

F04 (`kernel/mach`) is on main, but K01 still uses `src/stubs/ports.rs`: one
reference-counted name per thread, shaped like Mach names (`n << 8 | 3`).
Swapping in F04 thread ports is a follow-up; `process.rs` does not change.

Main-thread setup (its `pthread_t`, TSD base and port) is done by the model
and by the QEMU guest kernel, standing in for dyld/libpthread init and the
`thread_set_tsd_base` call, which are not K01.

## Limits

- No timed ulock waits, no shared (cross-process) ulocks, no `bsdthread_ctl`
  (QoS overrides, thread policy), no kevent or workloop upcalls (K04), no
  suspended create, no terminate-with-semaphore.
- QoS and scheduling flags are accepted and ignored: one vCPU, FIFO.
- A woken waiter's return value is the waiter count at wake time.
- The QEMU guest preempts only at system calls (no timer interrupt), runs
  with the MMU off (EL0 can reach all RAM) and uses the ports stub, not F04.
  It is K01 evidence, not the Tirol kernel.
