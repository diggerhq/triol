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

The hub (`src/events.rs`) never blocks and never touches a scheduler. A call that must wait returns `Outcome::Block(WaitId)`. The hub calls `wake(id)` when the wait might finish, and the caller runs `Hub::resume` when the thread runs again. The file layer is reached only through the `Files` trait, plus two hooks: `fd_changed` and `fd_closed`. `src/fdlayer.rs` implements `Files` over F01 (`kernel/vfs`): F01's `Proc` is the descriptor table and regular files are F01 files. F01 has no pipes or kqueue objects, so the layer marks F01 descriptors for those and keeps the pipe bytes.

## Evidence

`./check.sh` runs on the host. `./check.sh --qemu` also boots the guest.

- `vectors/*.trace` with `.expected`: eight hand-checked traces. They cover levels and edges, errors and receipts, wake order, close/timeout/cancel races, descriptor reuse, timers, USER and limits.
- `tools/model.py`: an independent model, written by a separate agent from SEMANTICS.md only, without access to `src/`. check.sh requires its output to be byte-identical to the Rust runner on every trace, including the model's own traces.
- `tests/vfs.rs`: regular F01 files. Readiness follows size minus offset, a write through one descriptor wakes a kevent blocked on another, an unrelated file doesn't wake it, and the number F01 reuses after close starts clean. The negative control skips the close hook and requires the hub to catch the stale knote by identity.
- `tests/races.rs`: all 120 orderings of write, close-and-reuse, deadline, cancel and kqueue close around a blocked kevent and a blocked poll. After each step it resumes only the waits the hub woke, as a scheduler would, and probes every wait it did not wake (re-running the call in a separate run of the same trace) to require that it would still block: a wait that could finish but was not woken is a lost wakeup. It also checks invariants, that every wait ends exactly once, and that no event is reported for a reused descriptor.
- `mutants.py` (negative controls): 15 planted bugs, each of which must make the tests fail. Eleven are in the hub: a close hook that keeps knotes, lost or reordered wakes, an `activate` that queues a knote without waking its waiters (must fail `every_ordering_keeps_invariants` by name), an ignored deadline, a timeout that wins over an event, no timer catch-up, CLEAR ignored, no poll wake, cancel left live, no EBADF on kqueue close, DISPATCH not disabling. Four are in the F01 layer: no generation bump, offset ignored, other descriptors on a file not told, pipe peer not told. The unmodified copy must pass.
- `qemu/`: the live two-task guest harness. See [qemu/README.md](qemu/README.md).

## Stubs

None. F01, F03 and A07 are merged and used as they are: descriptors come from `kernel/vfs` through `src/fdlayer.rs`, the guest's threads run on F03's `Scheduler` (`kernel/threads`) through `qemu/src/threads.rs` (a hub wait is an F03 `park`, a hub wake an `unpark`), and the guest's vectors, trap entry and EL0 IRQ delivery are A07's (`kernel/traps`), as in F03's harness since F03-2.

## Unknowns

- The **choice** rules need A09 native capture on a Mac. This PR doesn't use a Mac.
- The G3 CLIs are sealed, so their use of these calls is unknown.
- Suspected differences from xnu, all recorded as **choice** until A09 captures them:
  - Returned `flags` may keep EV_ADD, and may drop RECEIPT.
  - EV_ADD on an existing disabled knote may re-enable it.
  - poll on a pipe write end after the reader closes may report POLLOUT|POLLHUP, not just POLLHUP.
  - NOTE_MACHTIME and the leeway/QoS timer bits return ENOTSUP here.
  - poll on a regular file at its end reports no POLLIN here; xnu may report regular files as always readable to poll.

## Child jobs (not in this path)

- `kernel/bsd`: own pipe and kqueue objects in the real descriptor table (F01's `Slot` has only console and file), call `Hub::fd_changed` and `Hub::fd_closed` as `src/fdlayer.rs` does, and retire the layer's placeholder files.
- Syscall wiring (kernel/bsd trap table): route 230, 362 and 363 to the hub, and return ENOSYS for the rest of the list.
- K04: `kevent64`/`kevent_qos`, workqueue and Mach port sources for libdispatch.
