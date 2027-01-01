# kernel/spawn — K11: process spawn and exec fidelity

`tirol-spawn` is a `no_std` crate with no dependencies and no unsafe code. It puts Darwin
rules on top of F06's process table:

- `posix_spawn` attributes and file actions, including `POSIX_SPAWN_CLOEXEC_DEFAULT`
- `execve` of thin arm64 Mach-O files and `#!` scripts
- process groups and sessions
- `proc_listpids` and the `proc_pidinfo` flavors Foundation and `ps`-style tools read

Status: **speculative on F06** (PR #166, `worker/F06`, not on main). Host-tested only. No
guest run, no Mac capture (see [Claim boundary](#claim-boundary)).

## Shape

F06 owns pids, parents, descriptors, images, exit and wait. This crate reaches F06 through
the `Lifecycle` trait. For each pid it keeps only what F06 lacks: pgid, sid, credentials,
`P_EXEC`, `p_name`/`p_comm`, the text path and the start time. Every spawn and exec must
go through `Spawner`. `Spawner::check` catches a process that bypassed it.

| Call | Notes |
|---|---|
| `Spawner::spawn(lc, parent, path, argv, envp, actions, &Attr)` | Steps: check attributes, then add `CLOEXEC_DEFAULT` closes, then resolve the image (Mach-O or one `#!` level), then F06 spawn, then `SETPGROUP`, then `SETSID`. If a post-activation step fails, the child is discarded and the spawn fails. `SETEXEC` execs the caller. |
| `Spawner::execve` | Same image resolution. Keeps group, session and credentials. |
| `setpgid` / `setsid` / `getpgid` / `getsid` | Follow the xnu `kern_prot.c` rules: ESRCH for a non-descendant or zombie, EPERM across sessions or for a leader, EACCES after exec, EINVAL for a negative pgid. |
| `proc_listpids(kind, typeinfo, buf)` | Kinds: ALL, PGRP, PPID, UID, RUID (TTY matches nothing). A NULL buffer returns the estimate `(n+20)*4`. Order: live processes newest first, then zombies. |
| `proc_pidinfo(caller, pid, flavor, arg, buf)` | `PROC_PIDTBSDINFO` (136 bytes), `PROC_PIDT_SHORTBSDINFO` (64), `PROC_PIDPATHINFO`. |

`f06/` is the adapter crate `tirol-spawn-f06`, which implements `Lifecycle` over the real
`tirol_process::Procs` and `tirol_vfs::Vfs`. Its `head` follows xnu
`exec_check_permissions`: the file must be a regular file with an execute bit, otherwise
EACCES. It then reads the first 512 bytes. `discard` is F06 `exit(127)` followed by the
parent's `wait4`.

## Errors and `T0 UNSUPPORTED`

`Error::Unsupported(what)` never counts as success. The BSD layer prints
`T0 UNSUPPORTED <launch> <what>` for it.

| Input | Result |
|---|---|
| Undefined flag bit `0x10`, `0x20`, `0x1000` | **EINVAL** and no child. This is the brief's negative control. **It diverges from the Mac:** xnu ignores unknown bits. |
| `START_SUSPENDED`, `_DISABLE_ASLR`, `_NANO_ALLOCATOR`, `_RESLIDE`, `_ALLOW_DATA_EXEC`, `_HIGH_BITS_ASLR` | `spawn_start_suspended`, `spawn_disable_aslr`, … |
| `SETSIGMASK` with a mask other than SIGKILL/SIGSTOP | `spawn_sigmask` (K03) |
| `SETEXEC` with file actions or `CLOEXEC_DEFAULT` | `spawn_setexec_actions` |
| Fat binary, arm64e | `exec_fat`, `exec_arm64e` |
| More than 16 `#!` words, or argv/actions/path over capacity | `exec_sh_args`, `exec_argv_capacity`, `spawn_actions_capacity`, `exec_path_capacity` |
| `proc_pidinfo` of another flavor, or of pid 0 | `pidinfo_flavor`, `pidinfo_kernel_task` |
| Byte-swapped, 32-bit or non-arm64 Mach-O | EBADARCH |
| Non-`MH_EXECUTE` Mach-O, unknown magic, nested `#!`, bad `#!` line | ENOEXEC |

`SETSIGDEF` is carried out exactly, because no process has handlers before K03. `RESETIDS`
sets the child's ids to the parent's real uid and gid.

## `#!` (Darwin, not Linux)

- The line ends at `\n` **or `#`**, and must end within 512 bytes.
- Blanks are only space and tab. Trailing blanks are dropped.
- Each blank-separated word is a **separate** argument. Linux passes the rest of the line as a single argument.
- The new argv is: interpreter words, then the script path in place of `argv[0]`, then `argv[1..]`.
- Only one interpreter level is allowed.
- The process name and text path are the interpreter's.

## Known divergences from the Mac

1. Undefined spawn flags return EINVAL, as the brief asks (xnu ignores them). Coordinator decision.
2. `SETEXEC` with `SETPGROUP`/`SETSID`: the group and session checks run on a copy before the exec. xnu fails after the exec.
3. `pbi_nfiles` is F06's descriptor table size (32) for a live process. xnu reports the size of its own allocated table.
4. There is no controlling terminal. `e_tdev` is NODEV, `e_tpgid` is 0, and `PROC_TTY_ONLY` matches nothing.
5. The text path is stored as given, without realpath. It holds at most 256 bytes.
6. Zombies in `proc_listpids` are ordered by the time `Spawner` noticed the exit. F06 does not expose the exit order.
7. pid 1 is the launchd stand-in and never exec'd here, so it lacks `PROC_FLAG_EXEC`.

## Tests

`./check.sh` runs these steps:

1. fmt
2. clippy `-D warnings`
3. the host tests
4. the `aarch64-unknown-none-softfloat` build
5. `mutants.py`: 23 planted bugs, each of which must fail the tests
6. the F06 adapter, when `../process` exists

`tools/with-f06.sh` runs all of it on a temporary tree made of `worker/F06`'s `kernel/`
plus this crate. The log is in `evidence/check.log`.

- `tests/common/mod.rs` is a test-only stub of F06's table (the brief allows stubbing the
  lifecycle under tests/).
- `vectors/attr.tsv` (21 rows) and `vectors/shebang.tsv` (18 rows) are replayed by
  `tests/vectors.rs`.
- `f06/tests/f06.rs` runs the same behaviour against the real F06 and F01.

## Claim boundary

- Host tests show these rules hold over a stub table and over the real F06 table.
- Not shown:
  - a guest run: no BSD syscall wiring yet
  - a Mac capture: pending for the coordinator
  - Foundation's `Process`/`NSTask` end to end
