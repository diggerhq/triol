# kernel/events QEMU guest harness (F07)

A standalone aarch64 guest (not the Tirol kernel) that drives
`tirol-events`' `Hub` from real EL0 code under QEMU. It proves that
`kqueue`/`kevent`/`poll`, entered by `svc #0x80` with Darwin numbers and the
Darwin ABI (x16 number, x0..x5 args, carry + errno on error), can block a
thread on `Outcome::Block`, wake it from a hub wake callback, and resume it on
its next run; that an all-blocked system with a deadline idles in `wfi` on the
EL1 physical timer and then calls `advance`; and that all-blocked with no
deadline is reported as a deadlock.

Cases (one line `F07Q CASE <name> PASS|FAIL ...` each, then `F07Q PASS`/`FAIL`):
`pingpong` (kevent EVFILT_READ over two pipes, 100 rounds), `poll` (same via
poll), `timeout` (poll/kevent 20 ms timeouts, EVFILT_TIMER 5 ms), `close_race`
(close of a watched fd and of a kqueue while another thread waits on it),
`reuse` (fd number reused after close: no stale knote), `file` (an F01
regular file: one thread blocks in kevent EVFILT_READ on its descriptor,
another writes through a second descriptor and wakes it; data follows size
minus offset through read and lseek; the number F01 reuses after close has no
old knote), `order` (wake order of
two waiters, one re-wait), `unsupported` (ENOSYS for 93/369/374/375/367/368,
EVFILT_PROC gives EV_ERROR ENOTSUP). After each case the kernel checks
exit codes, `stats.stale == 0`, no leaked fds/waits, `Hub::check()`, and
`rewaits <= blocks`.

**Caveat: threads, not processes.** Each case is one process; its two or
three tasks are EL0 threads sharing one address space and one fd table.
Nothing here tests cross-process behaviour.

**Harness-only calls (not Darwin):** `svc #0` with x16 = 1 spawn, 2 join,
3 exit thread, 4 exit process, 5 print. Only `svc #0x80` is Darwin.

## Stubs

None. Vectors, trap entry and return are A07's (`kernel/traps`): the
harness installs them with `install_vectors`, registers `Callbacks` for
`svc` and EL0 faults and `set_irq_hook` for the timer (A07-1 acknowledges
and ends the IRQ around the hook), and enters EL0 with `run_user`, as F03's
harness does since F03-2. Every callback saves the running thread, handles
the call or IRQ, and loads the next thread into the frame A07 erets to.
FIQ, SError and AArch32 traps, which A07 does not pass to a callback, end
`run_user` and fail the case (`fault=async`).

Threads are not stubbed: `src/threads.rs` runs them on F03's `Scheduler`
(`kernel/threads`, merged). A thread blocked in kevent or poll is `park`ed;
the hub's wake callback `unpark`s the thread parked on that `WaitId` and
ignores any other (no stray permit). spawn/join use F03's generation-checked
`Tid`. No timer preemption, so each case's order is a function of its code
and the hub's wakes. QEMU runs with `-nic none`, so the guest needs no
network option ROM (Debian's `qemu-system-arm` without recommends lacks
`efi-virtio.rom`).

Descriptors are not stubbed: they come from F01 (`kernel/vfs`, merged)
through `src/fdlayer.rs`, over one static F01 filesystem. Darwin `open` (5)
and `lseek` (199) reach F01 directly; pipes (42) and kqueue descriptors are
F01 descriptors that the layer marks (F01 has no pipe or kqueue objects).

## Run

    ./check-qemu.sh        # everything below, prints a summary, exit 0 = OK

or by hand (from this directory):

    CARGO_TARGET_DIR=target/pass cargo build --locked --target aarch64-unknown-none-softfloat
    python3 -I run.py target/pass/aarch64-unknown-none-softfloat/debug/tirol-events-qemu --expect expect/pass.txt [--icount]

`run.py` boots `qemu-system-aarch64 -M virt,gic-version=3 -cpu cortex-a72
-nographic -kernel <elf>` and compares every `F07Q` line except `F07Q STAT`
(timing-dependent; printed to stderr) with `expect/pass.txt`.

Negative controls (Cargo features; `check-qemu.sh` expects each failure):

| feature       | planted bug                              | expected line                          |
|---------------|------------------------------------------|----------------------------------------|
| `break-wake`  | hub wake callbacks dropped               | `F07Q CASE pingpong FAIL deadlock`     |
| `break-close` | close() skips `Hub::fd_closed`           | `F07Q CASE reuse FAIL stale=...`       |
| `break-idle`  | idle spins, re-resumes every waiter      | `F07Q CASE timeout FAIL busy_loop`     |
