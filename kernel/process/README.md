# F06: process lifecycle (`kernel/process`)

`tirol-process` is a `no_std` process table with Darwin-shaped results for `posix_spawn`
(argv, environment, file actions), `execve`, `pipe`, descriptor inheritance and
close-on-exec, `exit`, `wait4` and `kill` with default signal dispositions. Orphans go to
pid 1, which reaps them. No allocation, no unsafe code.

```sh
kernel/process/check.sh      # fmt, clippy, tests, aarch64 build, Linux host model, mutants
python3 -I mutants.py        # the mutation controls alone
python3 -I tools/host_model.py   # the case vector with real processes on this host
```

CI row: `{ name: "F06 kernel/process", run: "kernel/process/check.sh" }`

## What is tested

- `tests/lifecycle.rs` (22 tests, fake loader): parent, successful child, failing
  children (ENOENT, ENOEXEC, each file action failing, a late action failing after earlier
  ones took references), repeated reaping (ECHILD), WNOHANG and selectors, reap order,
  pipe EOF when the last writer goes, SIGPIPE death of a writer with no reader, full-pipe
  blocking and `PIPE_BUF` atomicity, a parent killed while sleeping in `wait4` (its live
  child and its zombie go to pid 1, which is woken and reaps both), kill results, pid
  wrap skipping zombies, a full table (EAGAIN) and 200 mixed rounds. `Procs::check()` runs
  after every call: no zombie holds an image or descriptor, pipe end counts equal the
  descriptors naming them, the F01 holder has exactly the files the table names.
- `tests/real.rs`: the same lifecycle with real images. Each image is a B05 task (A05
  image, A06 frames and ASID) with an F03 scheduler running its first thread, ended by
  `tirol_threads_b05::end_process`. Frames, ASIDs and F01 open files return to zero after
  every lifecycle, a load that runs out of memory leaves no task, a failed `execve` keeps
  the old task. Negative control: a release that skips `end_process` (a reap that leaks
  its handle) is caught by the baseline check.
- `tests/vector.rs` replays the 19 cases of `vectors/cases.tsv` and must produce the
  `darwin` column. `tools/host_model.py` runs the same cases with real processes
  (`os.posix_spawn`, `pipe`, `waitpid`, `kill`, `/bin/sh`); `check.sh` requires its output
  to equal the `linux` column on the Linux builder.
- `mutants.py`: 14 planted bugs (exit leaks its image, exit keeps descriptors, reap leaves
  the zombie, no reparenting, Linux reap order, kill of a zombie fails, SIGPIPE does not
  kill, no spawn rollback, cloexec survives spawn, failed exec drops the old image, the
  last writer does not wake the reader, unshifted exit status, `wait4` never sleeps, glibc
  PSFA_CLOSE). Each must build and fail the tests; the unmutated copy must pass.

## The `darwin` column is not a Mac capture

The expected Darwin results come from xnu source facts (revision in `PROVENANCE.json`),
not from a run on a Mac: the brief allows GitHub Actions only. The Linux column is a real
run. Agreement on 16 cases and the 3 pinned divergences below are strong evidence, not a
capture. A Mac run of `tools/host_model.py` is the missing step: **blocked** on access to
the reference Mac.

## Divergences (Darwin vs the Linux builder)

| Case | Darwin (xnu) | Linux (glibc) |
|---|---|---|
| `wait_order` | newest exited child first: `pinsertchild` and `proc_reparentlocked` insert at the head, `wait4` walks from the head | oldest first |
| `psfa_close_not_open` | `PSFA_CLOSE` of a descriptor that is not open fails the spawn with EBADF | ignored, spawn succeeds |
| `dup2_same_fd` | `PSFA_DUP2` with equal descriptors is a plain `dup2`: close-on-exec stays, the child does not get it | clears close-on-exec, the child gets it |

Also different from xnu, not observable in the cases: a pipe never grows past
`PIPE_SIZE` (xnu may grow a busy pipe to 64 KiB); the wait status of a signal death never
carries `WCOREFLAG` (no core dumps); a parent is woken only by a child its `wait4`
matches (xnu wakes on any child exit and rescans).

## Unsupported (`Error::Unsupported`, never a success)

`spawn_attr` (any `posix_spawnattr` flag: K11), `kill_group` (pid ≤ 0), `wait_pgrp`
(selector 0 or < -1), `wait_options` (anything but WNOHANG), `signal_stop` (SIGSTOP,
SIGTSTP, SIGTTIN, SIGTTOU), `signal_init` (signals to pid 1), `init_exit`, `exec_init`,
`args_capacity` (strings past 1 KiB per process, under `ARG_MAX`). Handlers, masks and
catching are K03. `fork` is not implemented: nothing in the F06 subset needs it (the
selected target spawns nothing; `posix_spawn` covers the observed spawn path).

Limits: 16 processes, 32 descriptors each, 8 pipes, 61 file descriptors system-wide.

## Stubs

- **C06 (program loading, in progress)**: stubbed by the `Exec` trait. `load(pid, path,
  args)` makes an image or fails with nothing left behind; `release` frees it. The tests
  plug in two loaders: a fake one (`tests/common`) and one that launches the same fixed
  one-page A05 image as a real B05 task for every known path. Neither places argv or the
  environment on the user stack: `Args` is handed to `load` for C06 to place.
- **Cross-process sleep**: a call that would sleep returns `Block` and records why
  (`Block::Wait`, `Read`, `Write`); the event that ends it clears it and counts a wake.
  Parking and waking the thread in F03 is the BSD layer's job, not done here.
- **F01 descriptor inheritance**: F01 has no call to give one `Proc`'s open file to
  another, so every file descriptor of every process is a descriptor of one shared F01
  `Proc`, duplicated with `Vfs::dup` (shared offset, as on Darwin). Side effects: one cwd
  for all processes and the 61-file system-wide limit.

## Proposed follow-ups

- F01: a call to share a slot between two `Proc`s (or `Vfs::fork_proc`), removing the
  shared holder and its shared cwd.
- BSD layer: map syscalls (`posix_spawn` 244, `execve` 59, `wait4` 7, `kill` 37, `pipe`
  42, `exit` 1) onto this table and park/wake F03 threads on `Block`.
- A Mac run of `tools/host_model.py` to turn the `darwin` column into a capture.

## API

`Procs::<Image>::new(&mut vfs)`; `spawn(vfs, loader, parent, path, argv, envp, actions,
attr_flags) -> Pid`; `execve`; `exit`; `kill(vfs, loader, caller, pid, sig)`;
`wait4(caller, sel, options) -> Waited::{Reaped{pid,status}, Nothing, Block}`; `pipe`;
`close`; `dup`; `dup2`; `set_cloexec`; `read` / `write -> Io::{Done(n), Block, Killed}`.
Accounting: `processes`, `zombies`, `live_pipes`, `open_fds`, `wakes`, `check`.
