# kernel/events (F07): event queues and asynchronous I/O

`poll`, `kqueue` and `kevent` for Tirol, with the READ, WRITE, TIMER and USER filters.

## Trigger

The consumer is planned, not measured. In v2, K04 ("Extend kqueue for dispatch") needs F07, and R02 (libdispatch) needs K04. C02's jq profile (`spec/dynamic/profile/jq-1.8.2-macos-arm64.json`) imports no `poll`, `select`, `kqueue`, `kevent` or dispatch symbols. The v1 G3 holdout is sealed. So the surface is the smallest one K04 can extend, and nothing here is driven by a recorded import.

## Surface

| Call | Darwin number | Status |
|---|---|---|
| `poll` | 230 | implemented |
| `kqueue` | 362 | implemented |
| `kevent` | 363 | implemented |
| `select` | 93 | ENOSYS (unsupported) |
| `kevent64`, `kevent_qos`, `kevent_id` | 369, 374, 375 | ENOSYS (unsupported; K04) |
| `workq_open`, `workq_kernreturn` | 367, 368 | ENOSYS (unsupported; K04) |

- Other known filters (AIO, VNODE, PROC, SIGNAL, MACHPORT, FS, VM, EXCEPT) return ENOTSUP.
- No Mach event sources. F04 is not used, because no consumer needs it yet.

## Public behavior vs internal conventions

[SEMANTICS.md](SEMANTICS.md) is the contract. Every rule in it is tagged with one of three labels:

- **public**: Darwin behavior from kqueue(2) and poll(2). Examples: EV_ERROR receipts, ENOENT on a missing knote, the close hook removing knotes, USER fflags operations, DISPATCH and ONESHOT.
- **choice**: behavior not yet observed on a Mac. Examples: collect order, ENOTSUP for unimplemented filters and flags, POLLNVAL after a close while blocked, EBADF for a waiter whose kqueue was closed, events winning over a simultaneous timeout.
- **internal**: wake conventions that no program can observe. Examples: wake-all in block order, re-running the call on resume (spurious wakes are harmless and counted as rewaits), absolute deadlines with no per-period loops.

The hub (`src/events.rs`) never blocks and never touches a scheduler. A call that must wait returns `Outcome::Block(WaitId)`. The hub calls `wake(id)` when the wait might finish, and the caller runs `Hub::resume` when the thread runs again. The file layer is reached only through the `Files` trait, plus two hooks: `fd_changed` and `fd_closed`. F01 will call these.

## Evidence

`./check.sh` runs on the host. `./check.sh --qemu` also boots the guest.

- `vectors/*.trace` with `.expected`: eight hand-checked traces. They cover levels and edges, errors and receipts, wake order, close/timeout/cancel races, descriptor reuse, timers, USER and limits.
- `tools/model.py`: an independent model, written by a separate agent from SEMANTICS.md only, without access to `src/`. check.sh requires its output to be byte-identical to the Rust runner on every trace, including the model's own traces.
- `tests/races.rs`: all 120 orderings of write, close-and-reuse, deadline, cancel and kqueue close around a blocked kevent and a blocked poll. It checks invariants, that every wait ends exactly once, and that no event is reported for a reused descriptor.
- `mutants.py` (negative controls): ten planted hub bugs, each of which must make the tests fail. Examples: a close hook that keeps knotes, lost or reordered wakes, an ignored deadline, a timeout that wins over an event, no timer catch-up, CLEAR ignored, no poll wake, cancel left live, no EBADF on kqueue close, DISPATCH not disabling. The unmodified copy must pass.
- `qemu/`: the live two-task guest harness. See [qemu/README.md](qemu/README.md).

## Stubs

F01 (file descriptors, PR #32) and F03 (threads, PR #31) are not merged. Nothing here path-depends on them.

- Host: `src/trace.rs` is a fake descriptor table with pipes and kqueues, used under the `std` feature for tests only. F01's table replaces it by implementing `Files` and calling `fd_changed` and `fd_closed`.
- Guest: `qemu/stubs/` holds a copy of F03's exception vectors, a minimal scheduler stub and a pipe table. See `qemu/README.md` for sources and commits. F03's scheduler replaces the stub: block on `WaitId`, wake by `WaitId`, and idle until `next_deadline(now)`.

## Unknowns

- The **choice** rules need A09 native capture on a Mac. This PR doesn't use a Mac.
- The G3 CLIs are sealed, so their use of these calls is unknown.
- Suspected differences from xnu, all recorded as **choice** until A09 captures them:
  - Returned `flags` may keep EV_ADD, and may drop RECEIPT.
  - EV_ADD on an existing disabled knote may re-enable it.
  - poll on a pipe write end after the reader closes may report POLLOUT|POLLHUP, not just POLLHUP.
  - NOTE_MACHTIME and the leeway/QoS timer bits return ENOTSUP here.

## Child jobs (not in this path)

- `kernel/bsd` (F01 owner): call `Hub::fd_changed` and `Hub::fd_closed` from the real descriptor table, and expose pipes.
- Syscall wiring (kernel/bsd trap table): route 230, 362 and 363 to the hub, and return ENOSYS for the rest of the list.
- K04: `kevent64`/`kevent_qos`, workqueue and Mach port sources for libdispatch.
