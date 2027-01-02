# kernel/kevent-ext QEMU guest harness (K04)

A standalone aarch64 guest (not the Tirol kernel) that drives
`tirol-kevent-ext`' `Engine` from real EL0 code under QEMU. It proves that
`kevent64` (369), `kevent_qos` (374) and `kevent_id` (375), entered by
`svc #0x80` with Darwin numbers and the Darwin ABI (x16 number, x0..x7 args,
carry + errno on error), can block a thread on a `calls::Pending`, wake it
from the engine's `Wake::Wait`, and resume it; that `Wake::Thread` requests
for the workqueue and for workloops become kernel-spawned servicer threads
fed by `Engine::service`; that an all-blocked system with a deadline idles in
`wfi` on the EL1 physical timer; and that an all-blocked system with no
deadline (or past the 3000 ms watchdog) is reported as `timeout`.

Cases (one line `K04Q CASE <name> PASS|FAIL ...` each, then `K04Q PASS`/`FAIL`):

- `mach_source`: A blocks in `kevent64` on EVFILT_MACHPORT
  (EV_ADD|EV_DISPATCH), B sends, A wakes with data=1 and receives the
  message; round 2 re-enables with MACH_RCV_MSG and a user buffer, and the
  message is received directly by kevent64 (fflags = kr 0, ext[1] = size).
  The port is then empty.
- `dispatch_after`: `kevent_qos(-1, WORKQ|ERROR_EVENTS)` adds a oneshot
  EVFILT_TIMER with NOTE_ABSOLUTE|NOTE_MACHTIME|NOTE_LEEWAY 10 ms ahead and
  returns 0 before the deadline; the idle loop sleeps in `wfi`; on expiry the
  kernel spawns a workqueue thread with the events from `Engine::service`,
  which checks ident/udata/data/flags and that it runs after the deadline.
- `timer_workloop`: `kevent_id` adds a 2 ms repeating timer to workloop
  `0xb0b10000001`; three deliveries arrive as Workloop requests (one
  servicer at a time), the third deletes the knote, and the workloop is gone
  afterwards (`kevent_id` with MUST_EXIST gives ENOENT).
- `read_source`: EVFILT_READ on a pipe through the workqueue; a writer thread
  writes 12 bytes; the servicer gets data = 12, reads them, deletes the knote.
- `user`: a thread blocks in non-workq `kevent_qos` on EVFILT_USER; another
  thread's NOTE_TRIGGER|NOTE_FFCOPY wakes it with the copied fflags.
- `unsupported`: QOS STACK_DATA, workloop PARKING, EVFILT_WORKLOOP and
  MACH_RCV_MSG without a buffer each fail ENOTSUP, and the kernel prints
  `T0 UNSUPPORTED <case> <what>` (what = the engine's `Unsupported` Display).

After each case that exits 0 the kernel checks: no open fds, no kqueues
besides the workq one, no knotes, no waits, no outstanding requests, no live
servicer threads, no failed servicers, no pending call, no queued kmsgs, and
`Engine::check()`; after teardown, no leaked Mach ports or kmsgs and
`Ipc::audit()`. Any problem is appended to the case's line and fails it.

**Caveat: threads, not processes.** Each case is one process; its tasks are
EL0 threads sharing one address space and one fd table.

**Caveat: servicers.** A servicer thread receives its events in registers
(x0 kind 1 workq / 2 workloop, x1 workloop id, x2 events pointer, x3 count;
the events are `kevent_qos_s` at the top of its stack) and finishes by
exiting through the harness, not by `workq_kernreturn`. Workloop servicers
are serialized (a new one is spawned only when the previous has exited).

**Caveat: time.** The guest's mach timebase is 125/3 (mach ticks = ns *
3 / 125), matching `Engine::new(125, 3)`.

**Harness-only calls (not Darwin):** `svc #0` with x16 = 1 spawn, 2 join,
3 exit thread, 4 exit process, 5 print, 6 register workq entry point
(stands in for `workq_open`/`bsdthread_register`), 7 wait until n servicers
have exited, 8 allocate a receive right, 9 send a simple message, 10 receive
a message (non-blocking), 11 destroy a receive right. 8..11 stand in for
`mach_port_allocate`/`mach_msg`; they go to `tirol-mach`'s `Ipc` and call
`Engine::port_changed`/`port_gone`. Only `svc #0x80` is Darwin; Darwin
numbers other than 3, 4, 6, 42, 362, 369, 374 and 375 return ENOSYS.

## Stubs (in `stubs/`, each replaced when its owner merges)

- `vectors.S`: copied from F07 `kernel/events/qemu/stubs/vectors.S` (itself
  F03's `kernel/threads/stubs/vectors.S` at `3616d7e9`, PR #31), symbols
  renamed `f07_` -> `k04_`, nothing else changed. Replaced by the
  IRQ-capable trap entry.

Threads are not stubbed: `src/threads.rs` (from F07) runs them on F03's
`Scheduler`. A thread blocked in kevent or in harness call 7 is `park`ed; the
engine's `Wake::Wait` unparks the thread parked on that `WaitId`. No timer
preemption. Descriptors and pipes come from F07's `kernel/events` fd layer
over F01. QEMU runs with `-nic none`.

## Run

    ./check-qemu.sh        # fmt, clippy, builds, 5 runs + -icount, negative control; exit 0 = OK

or by hand (from this directory):

    CARGO_TARGET_DIR=target/pass cargo build --locked --offline --target aarch64-unknown-none-softfloat
    python3 -I run.py target/pass/aarch64-unknown-none-softfloat/debug/tirol-kevent-ext-qemu --expect expect/pass.txt [--icount]

`run.py` boots `qemu-system-aarch64 -M virt,gic-version=3 -cpu cortex-a72
-nographic -kernel <elf>` and compares every `K04Q` and `T0 ` line except
`K04Q STAT` (timing-dependent; printed to stderr) with `expect/pass.txt`,
which was generated from a run and inspected line by line.

Negative control (Cargo feature; `check-qemu.sh` expects the failure, with
every other case still passing):

| feature              | planted bug                                  | expected line                         |
|----------------------|----------------------------------------------|---------------------------------------|
| `drop-machport-wake` | engine drops the first `port_changed` wake   | `K04Q CASE mach_source FAIL timeout`  |
