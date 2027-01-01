# kernel/signals — K03: BSD signals and Mach exceptions

`tirol-signals` is a `no_std`, `forbid(unsafe_code)` model of Darwin arm64 signal
delivery and exception ports, with the syscall layer the kernel calls:

- `proc` — per-process actions, per-thread masks, pending sets, alternate stacks;
  `deliver` builds the Darwin frame (siginfo, ucontext, mcontext at
  `(sp - 976) & !15`, alt stack when `SA_ONSTACK`); `sigreturn` checks the
  `uctx ^ salt` token, restores x0–x28, fp, lr, sp, pc, NZCV and the mask.
- `sys` — sigaction (46), sigprocmask (48), sigpending (52), sigaltstack (53),
  kill (37), setitimer (83, ITIMER_REAL), sigsuspend (111), sigreturn (184),
  `__pthread_kill` (328), `__pthread_sigmask` (329). Anything else is `NotMine`;
  known calls used in ways K03 does not serve return `Sys::Unsupported(name)`,
  which the kernel prints as `T0 UNSUPPORTED <launch> <name>`.
- `exc` — thread/task/host exception ports, triage in that order,
  `mach_exception_raise`/`exception_raise` request and reply encoding,
  `*_set_exception_ports` decoding, exception→signal mapping, EXC_CRASH code.
- `crash` — the one-line crash record the kernel logs when a signal kills.

## Run

```sh
kernel/signals/check.sh          # fmt, clippy, tests, facts, negatives, mutants, aarch64 build
kernel/signals/check.sh --qemu   # + boots the EL0 guest under QEMU TCG and grades it
```

Toolchain: Rust 1.90.0 with `aarch64-unknown-none-softfloat`, rustfmt, clippy;
`qemu-system-aarch64` and python3 for `--qemu`. CI row (coordinator to add):

```yaml
{ name: "K03 kernel/signals QEMU", run: "kernel/signals/check.sh --qemu" }
```

## Evidence

- Guest (`qemu/`): K02's boot harness, one task with two EL0 threads running
  `qemu/src/probe.S`. Main installs SIGSEGV (SA_SIGINFO|SA_ONSTACK), SIGALRM and
  SIGUSR1/2 handlers and a task exception port. It faults on an unmapped load (server
  declines → SIGSEGV on the alt stack), stores to a read-only page (server mprotects,
  replies KERN_SUCCESS, the store retries), waits for SIGALRM in sigsuspend, raises
  SIGUSR1 while blocked and SIGUSR2 with `__pthread_kill`, calls ITIMER_VIRTUAL
  (T0 UNSUPPORTED), then faults with SIGSEGV at SIG_DFL: crash record plus EXC_CRASH.
- `qemu/expect/pass.txt` pins the whole transcript (regression).
- `reference/mac-el0.txt` (= `vectors/v0.json` `el0`) is the reference profile: the
  17 observations a Darwin arm64 run of the same program should make, written from
  public xnu sources. `tools/profile.py` grades the guest against it.
- Negative control: feature `planted-si-addr` makes the kernel report
  `si_addr + 8`; the host test, the transcript and the profile all fail on it.
- `mutants.py` plants 12 bugs one at a time; each must fail `cargo test`.
- `tools/facts.py` checks 28 ABI numbers against
  `runtime/libsystem_kernel/facts/xnu-l04.json`; an altered copy must fail.

## Not verified

The reference profile is a model, not a Mac capture (no Mac was allowed). Values
that could differ on real hardware and are flagged there: `si_code`/`si_pid` 0 for
kill and `__pthread_kill`; delivery order when several signals are pending (lowest
number gets the outermost frame).

## Stubs

- **F06 process model** (PR #166 not merged): `Proc` owns the signal state for one
  process; `env::Env` asks for pid existence and thread ports. `kill` to another pid
  returns `Sys::Remote` for F06 to post; `kill` to a process group is unsupported.
- **F04 IPC**: F04 cannot send kernel-originated messages or serve kernel-object MIG
  routines, so the guest harness carries a `mach_msg` stand-in with fixed port names:
  it delivers raises to the exception port, serves `*_set_exception_ports`, and routes
  the raise reply back to triage. The message bytes are this crate's encoders.
- **Threads**: no K01 `pthread_create`; the harness creates the server thread.
- **Timer**: a virtual clock advanced when no thread is ready; no timer IRQ.
- **mcontext NEON state**: written as zeros, not restored.

## Divergences

- EXC_CRASH: xnu stops the other threads in exit and sends EXC_CRASH to a port
  outside the dying task. The guest lets the in-task server receive it, so the
  message is observable; the profile leaves that line out.
- `EXCEPTION_STATE*` behaviors: `T0 UNSUPPORTED exc_behavior_state`, then the next
  level.
- SIGSTOP/SIGTSTP/SIGTTIN/SIGTTOU default action: `Delivery::Unsupported("sig_stop")`.
