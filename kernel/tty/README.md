# kernel/tty — console TTY and line discipline (K14)

A Darwin-compatible terminal layer: termios, the canonical/raw line discipline, job
control on the controlling terminal, the console (serial + V01 boot screen) and
pseudo-terminals. `no_std`, no `unsafe`, no allocation, no dependencies.

| Module | What |
|---|---|
| `consts`, `termios` | Darwin arm64 ABI: 72-byte `struct termios` (u64 flags), 8-byte `winsize`, ioctl numbers, defaults (`vectors/facts.txt`) |
| `ldisc` | Line discipline: ICANON editing (ERASE/KILL/WERASE/REPRINT/LNEXT/EOF/EOL), echo (ECHOCTL, ECHOE, ECHOKE), ISIG (^C ^\ ^Z ^T), IXON/IXANY, ICRNL/INLCR/IGNCR, OPOST/ONLCR/OXTABS/OCRNL/ONOCR, IUTF8 erase, VMIN/VTIME against a caller clock |
| `jobs` | Sessions, process groups, controlling terminal, POSIX orphaned groups |
| `dev` | `Ttys`: `/dev/console`, `/dev/tty`, `/dev/ptmx`, `/dev/ttys000..015`; open/close/read/write/ioctl, SIGTTIN/SIGTTOU/EIO, hangup |

Unknown ioctls return `Error::Unsupported`, whose `name()` is the T0 entry point
`tty_ioctl_<cmd hex>`.

## Check

`./check.sh` — fmt, clippy, host tests, `aarch64-unknown-none-softfloat` build, and
`mutants.py` (16 planted bugs, each must fail a test).

- Positive: `tests/session.rs` replays `vectors/raw-session.txt`, a scripted serial
  session where a job switches to raw mode, reads keys (including ^C, ^Z, arrows) as
  data, restores the terminal, then gets cooked-mode editing and ^C as SIGINT.
- Negative control: `vectors/wrong-pgrp.txt` expects ^C to hit the shell while the job
  is in the foreground; the interpreter must reject it. `tests/jobs.rs`
  `ctrl_c_goes_to_the_foreground_job_only` checks the same directly.

Evidence is host-only: no guest (QEMU) run and no Mac capture yet.

## Stubs

- Process lifecycle (B05, F06): `Jobs::spawn`, `mark_exec`, `exit`, `set_stop_sigs`
  stand in for fork/exec/exit and signal dispositions.
- Signal delivery (F06): the `Signals` trait.
- VFS routing (F01, merged): bound where F01 has something to bind to. Descriptors 0-2
  are F01 `Slot::Console(n)`; the BSD layer serves them through `Ttys::stdio(pid)`, and
  `OpenFlags::from_open` reads F01's `open(2)` flag values (`tests/vfs.rs`). F01 has no
  device nodes, so opening `/dev/tty`, `/dev/console`, `/dev/ptmx` or `/dev/ttysNNN` by
  path still goes through `Dev::lookup`, and `Handle` is the terminal's open file
  description until F01 can carry one.

## Divergences and unverified facts

- ^T sends SIGINFO but prints no kernel `load:` line.
- TCSETAW/TCSETAF do not wait for output to drain (output is taken synchronously).
- Unverified against a Mac: slave open before `unlockpt` → EAGAIN; master read after
  the slave closes → 0; TIOCNOTTY on a non-`/dev/tty` fd → ENOTTY; `TIOCGPGRP` with no
  foreground group → 100000 (`NO_PID`).
