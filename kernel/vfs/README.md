# kernel/vfs — F01 local file and descriptor semantics

`tirol-vfs` is a `no_std`, allocation-free, `forbid(unsafe_code)` in-memory filesystem with
Darwin-shaped results: byte-accurate reads and writes, open file descriptions shared by `dup`,
lowest-free descriptors, arm64 `struct stat` bytes, seek, rename, hard and symbolic links, and the
errno each path error gives on the reference Mac. It has no host access: every path resolves inside
its own tree, and `..` at the root is the root.

```sh
./check.sh            # fmt, clippy -D warnings, tests, aarch64-unknown-none-softfloat build, vector pins
python3 mutants.py    # 31 planted bugs (mostly the Linux behavior) must each fail the tests
```

## How it was built

1. `vectors/ops.txt`: a frozen scenario (a test tree with links, a dangling link, a symlink loop,
   Unicode names; then 225 ordered calls, including the workload probes `files.c` and `symlink.c`).
2. `tools/host_model.py` ran it on the reference Mac (3 identical runs) → `vectors/darwin.out`;
   `tools/stat_layout.py` checked the `struct stat` offsets there. Details and hashes:
   `evidence/capture.md`. `vectors/linux.out` shows where a Linux model would have been wrong
   (51 result lines).
3. `tests/scenario.rs` replays the same file on this crate and compares every line with
   `darwin.out`. Deliberate differences are pinned in `vectors/divergences.txt`; ops a host cannot
   run (leaving the case directory) are pinned in `vectors/escape.expect`.

## API (for the BSD syscall layer)

`Vfs::new()` (const, fits a static), `new_proc()` → `Proc` (console on fds 0–2, cwd `/`, umask
022), then `open`/`openat`, `close`, `dup`, `dup2`, `fcntl` (DUPFD, DUPFD_CLOEXEC, GETFD, SETFD,
GETFL, SETFL), `getpath` (F_GETPATH), `read`, `pread`, `write`, `pwrite`, `lseek`, `ftruncate`,
`fstat`, `stat` (follow or not), `mkdir`, `rmdir`, `unlink`, `unlinkat`, `rename`, `link`, `linkat`,
`symlink`, `readlink`, `chdir`, `fchdir`, `exists`, `for_each_entry`, `close_on_exec`, `exit_proc`.
`Stat::encode()` gives the 144 bytes `stat(2)` copies out. Errors are `Error::Errno` (positive
Darwin errno), `Error::Unsupported(what)` (report `T0 UNSUPPORTED`, return ENOSYS; never success),
or `Error::Console(n)` (fd is a console stream the BSD layer owns).

## Unsupported or different from the reference Mac

- **Names are byte-exact.** APFS lookups are case-insensitive and Unicode-normalization-insensitive
  (observed); Tirol's are not (`divergences.txt` D1). Names are stored and listed as given bytes; no
  normalization on create.
- No permission enforcement: no EACCES/EROFS, uid/gid 0, mode bits stored and reported only.
- Times are a logical clock (seconds = event counter, nanoseconds 0); atime = mtime.
- `st_dev` is a constant, inode numbers count up from 3 and are never reused (APFS also did not
  reuse in the capture); `st_flags`, `st_gen` are 0.
- No `getdirentries64` record encoding yet (`for_each_entry` gives names in creation order).
- Unsupported → `Error::Unsupported`: open flags outside O_ACCMODE/NONBLOCK/APPEND/NOFOLLOW/CREAT/
  TRUNC/EXCL/NOCTTY/DIRECTORY/SYMLINK/CLOEXEC (`open_flags`), other fcntl commands (`fcntl_cmd`),
  SEEK_HOLE/SEEK_DATA (`seek_hole_data`), writing an O_SYMLINK descriptor (`write_symlink`), F_GETFL and F_SETFL
  on a console fd (`Error::Console`).
- Not verified on the Mac (project choices): `rmdir /` and `rename /` give EBUSY; creating a file in
  a removed cwd succeeds; hard link count limit (EMLINK at 65535).
- Capacities: 96 nodes, 128 directory entries, 256 KiB data in 512-byte blocks, 32 KiB per file
  (EFBIG beyond), 64 open file descriptions system-wide (ENFILE), 64 descriptors per process (EMFILE).
  Exhausting nodes, entries or blocks gives ENOSPC and changes nothing.

## Shell redirection

A parent and its `fork_proc` child share one VFS and inherited open file descriptions.
A child can open with `O_CREAT | O_WRONLY | O_TRUNC` or `O_APPEND`, redirect with
`dup2`, then call `close_on_exec`. Writes remain visible after `exit_proc`.
When the system open table is full, `ENFILE` leaves the path and its contents intact.
Saved console descriptors support `F_DUPFD_CLOEXEC`, `F_SETFD` and `F_GETFD`.
These flags are local to each descriptor and copied at fork. See `tests/limits.rs`.

## Anonymous pipes

`pipe(&mut proc)` returns the lowest two available descriptors, read end first.
Each pipe reserves one anonymous node, two open descriptions and eight 512-byte
blocks. The 4096-byte capacity is an F01 harness limit. The separate F06 process
model uses 16384 bytes. Both keep writes up to 512 bytes atomic. Larger writes
can return short counts. Aliases from fork and dup keep the same end alive.
The final writer close lets readers drain queued bytes before EOF. The final
reader close makes subsequent nonempty writes return EPIPE.

Use `read` and `write` directly for kernel buffers. For guest copyout, check
`is_pipe` and serialize `pipe_peek`, copyout and `pipe_consume` under the same
exclusive access. Skip consume if copyout fails. Positioned I/O returns ESPIPE.
F01 reports EAGAIN when a read or write would block. Scheduling, signal delivery
and syscall wiring belong to the caller. See `tests/pipes.rs`.

## Integration

B02's task keeps a fixed 3-slot descriptor table for the console; the task owner (B05) embeds one
`Proc` per task, routes fds ≥ 3 (and any `Error::Console`) accordingly, and calls `exit_proc` on task
exit and `close_on_exec` on exec. Wiring the file syscalls (x16 selectors) belongs in `kernel/bsd`.

### B05 integration (`tests/b05.rs`)

Against B05's real handle table (`tirol-tasks`, merged in 66b378f; a dev-dependency only, the library
still has no dependencies). The tests show: console fds 0-2 agree; both tables hand out the same lowest free fd; B05's
ascending `close_all` followed by `exit_proc` closes the same descriptors and frees unlinked-open
files; two tasks keep separate tables over shared files. Two gaps, pinned so they fail when fixed:
B05's table has 8 slots, F01's has 64 (fd 8 has no B05 slot), and B05 has no close-on-exec bit, so the
owner must mirror `close_on_exec`. One table owner is B06 or coordinator work.
