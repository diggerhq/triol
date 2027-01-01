# kernel/kevent-ext (K04): kqueue for dispatch

The kqueue surface libdispatch uses, on top of F07 (`kernel/events`):
`kevent64`, `kevent_qos`, `kevent_id`, EVFILT_MACHPORT, EVFILT_USER,
EVFILT_TIMER with leeway and Mach time, the workqueue kqueue, and workloops.
[SEMANTICS.md](SEMANTICS.md) is the contract; every rule is tagged
**public**, **choice** or **internal** as in F07.

## Surface

| Call | Darwin number | Status |
|---|---|---|
| `kevent64` | 369 | implemented (blocks; timeout) |
| `kevent_qos` | 374 | implemented; `KEVENT_FLAG_WORKQ` posts thread requests |
| `kevent_id` | 375 | implemented; workloops created/destroyed by id |
| `KEVENT_FLAG_STACK_DATA`, `PARKING`, servicer bits | — | ENOTSUP, `T0 UNSUPPORTED <launch> kevent_flag` |
| AIO, VNODE, PROC, SIGNAL, FS, VM, EXCEPT, WORKLOOP filters | — | ENOTSUP, `T0 UNSUPPORTED <launch> kevent_filter_<n>` |
| MACH_RCV_MSG into the stack buffer (`ext[0] == 0`) | — | ENOTSUP, `T0 UNSUPPORTED <launch> kevent_rcv_stack` |

Filters: READ, WRITE, TIMER (NOTE_SECONDS/USECONDS/NSECONDS/MACHTIME,
NOTE_ABSOLUTE, NOTE_LEEWAY: leeway never delays a deadline), MACHPORT
(message count, or direct MACH_RCV_MSG into `ext[0]`/`ext[1]`, EV_VANISHED on
port death), USER (NOTE_TRIGGER and the fflags operations). Flags include
EV_UDATA_SPECIFIC (udata is part of the knote key), EV_DISPATCH, EV_ONESHOT,
EV_CLEAR, EV_RECEIPT, EV_VANISHED.

## How a kernel drives it

`src/engine.rs` never blocks and never touches a scheduler. `src/calls.rs`
decodes a `svc #0x80` with x16 = 369/374/375 (Darwin ABI: x0..x7 args, carry
+ errno) against user memory and returns done, error, or `Pending` (block on
a `WaitId`). The engine reports through one callback:

- `Wake::Wait(id)`: make the blocked thread runnable; it calls `resume`.
- `Wake::Thread(target)`: a **thread request** for the workq kqueue or a
  workloop. The kernel starts (or reuses) a workqueue thread and hands it
  events with `Engine::service(target, out)`; one request per queue is
  outstanding, re-posted while events remain.

Hooks: `fd_changed` / `fd_closed` (descriptors, F01 through F07's `Files`
trait), `port_changed` / `port_gone` (Mach receive rights, through the
`Ports` trait), `advance(now)` and `next_deadline` (time, Mach ticks with the
125/3 timebase). `take_unsupported` yields the entries for T0 lines.

## Evidence

`./check.sh` (host) and `./check.sh --qemu` (also the guest).

- `vectors/*.trace` + `.expected`: seven traces (descriptors, Mach ports,
  timers, UDATA_SPECIFIC, workq/workloop, and the model's own two), hand
  reviewed before their expected output was recorded.
- `tools/model.py`: independent model written by a separate agent from
  SEMANTICS.md only (no access to `src/`); must be byte-identical to the Rust
  runner on every trace. The three divergences it found were engine bugs or
  gaps in the contract, fixed in both.
- `tests/dispatch.rs`: libdispatch's usage shapes on the host, over the real
  F04 Mach IPC (`kernel/mach`): `dispatch_after` on the workq (absolute
  MACHTIME deadline with leeway), a timer source on a workloop, a read
  source, a mach receive source with direct receive, a mach source waking a
  blocked `kevent64`, one request per queue and re-post. These are stand-ins
  for the upstream tests, not those tests.
- Negative control (the brief's): feature `drop-machport-wake` drops one
  EVFILT_MACHPORT wakeup; check.sh requires exactly the two mach scenarios to
  fail, with `mach source timed out: the EVFILT_MACHPORT wakeup was lost`.
- `mutants.py`: 19 planted engine/ABI bugs, each must make the tests fail;
  the unmodified copy must pass.
- `qemu/`: EL0 guest under QEMU, with calls through `svc #0x80` 369/374/375. Six cases: a mach source waking a blocked `kevent64`, dispatch_after on the workq with a servicer thread, a timer on a workloop, a read source, EVFILT_USER, and T0 UNSUPPORTED lines. Each passes 5 runs plus one `-icount` run. With `drop-machport-wake`, it must print `K04Q CASE mach_source FAIL timeout`. See [qemu/README.md](qemu/README.md).

## Stubs

- F07 (`kernel/events`, merged, not accepted): used for `Files`, `Level`,
  `Outcome`, `WaitId`, its ABI constants and (in tests/trace) its F01
  descriptor layer. If F07 changes those, K04 follows.
- K01 (`kernel/pthread`, merged; acceptance waits on F03): not linked. K01
  marks `workq_kevent_return`, `workloop_return` and `setup_dispatch`
  unsupported; K04 exposes `Wake::Thread` + `Engine::service` for them.
  Wiring the two is a child job (below).
- F04 (`kernel/mach`): dev-dependency only; tests adapt its `Ipc` to `Ports`.
- Guest stubs: see `qemu/README.md`.

## Unknowns and limits

- Upstream libdispatch tests in a guest: **blocked**. There is no libdispatch
  build, userland or SDK in this repository, and importing external source is
  out of scope (A11). Needs R02.
- The **choice** rules need A09 native capture on a Mac.
- F04 has no MACH_RCV_LARGE, no peek and no port sets. The engine passes
  MACH_RCV_LARGE through `Ports`, but over F04 a message too large for
  `ext[1]` is destroyed (MACH_RCV_TOO_LARGE); MACHPORT on a port set is
  EINVAL (not a receive right).
- One vCPU: `qos` is stored and reported, never used to order delivery;
  leeway is accepted and ignored (deadlines are exact).
- Not done here (child jobs): syscall table wiring for 369/374/375 in the
  kernel's BSD layer; K01 upcalls (`workq_kevent_return`,
  `workloop_return`, thread-request servicing) onto `Wake::Thread` /
  `Engine::service`; F04 port-change hooks calling `port_changed` /
  `port_gone`; MACH_RCV_LARGE in F04; EVFILT_WORKLOOP (thread-bound
  workloops, kqueue-based sync).
