# tirol-mach (F04)

Mach port rights and messages: per-task name spaces; receive, send, send-once and
dead-name rights; message transfer with all-or-nothing rollback; bounded queues with
timeouts; port destruction and task teardown. Five Mach traps on top. `no_std`,
`forbid(unsafe_code)`, no allocation, fixed tables, one path dependency (`../memory`, A06).

```sh
kernel/mach/check.sh            # fmt, clippy -D warnings, host tests, aarch64-unknown-none-softfloat build, vector shape
python3 kernel/mach/mutants.py  # 22 planted bugs, each must fail the tests
```

Toolchain: the repository's `rust-toolchain.toml` (1.90.0) plus `clippy`.

## Status

Speculative start. The ticket's trigger, a *measured* Mach dependency, has not happened:
no merged or open guest path calls a Mach trap yet (only A02's synthetic
`task_self_trap` call site). Host evidence passes. The **guest** two-endpoint round trip is
**blocked** on the EL0 `svc #0x80` to Mach dispatch (A07/B03 entry path); B01, B03 and
B05 are on main. `tests/roundtrip.rs` runs the exchange through the trap
layer against real A06 address spaces. `b05/` integrates with B05: two tasks
launched by the real B05 launcher exchange messages through their own data segments,
names stay per task, read-only, guard and text pages fault, and Mach teardown plus B05
exit return every port, message and frame. Neither is a guest run.

## Layers

| Module | Does |
|---|---|
| `abi` | Trap indices, `kern_return_t` and `mach_msg_return_t` values, right types, dispositions, header bits, options |
| `msg` | Wire format (24-byte header, optional body of port descriptors, inline data, 8-byte trailer on receive); `parse_send`, `encode_send` |
| `ipc` | The model: `Ipc` with tasks, ports, name entries and in-flight messages; `send`, `receive`, `deallocate`, `mod_refs`, `destroy_task`; `audit()` recounts every right |
| `trap` | `Ipc::trap(task, space, mem, x16, args, now) -> Trap { Return, Block, Unsupported }`, plus `ready` / `resume` for parked `mach_msg` |

## Traps

x16 = -index sign-extended, result in x0, no carry flag (A02 `mach.nr.sign`, `mach.ret`).

| x16 | Trap | Notes |
|---|---|---|
| -26 | `mach_reply_port` | New port, receive right in the caller; `MACH_PORT_NULL` when the name table is full |
| -28 | `task_self_trap` | Send right to the caller's task port (kernel object), merged into one name |
| -18 | `_kernelrpc_mach_port_deallocate_trap(target, name)` | |
| -19 | `_kernelrpc_mach_port_mod_refs_trap(target, name, right, delta)` | delta is a signed 32-bit value |
| -31 | `mach_msg_trap(msg, option, send_size, rcv_size, rcv_name, timeout, priority)` | options SEND, RCV, SEND_TIMEOUT, RCV_TIMEOUT; timeout in ms |

kernelrpc `target` must name a send right to the caller's own task port, else
`MACH_SEND_INVALID_DEST` (XNU `port_name_to_current_task_noref`): a task cannot act on
another task's space even holding its task port. Anything else is
`Trap::Unsupported`, with `what` names `mach_<n>`, `mach_nr` (x16 not a negative 32-bit
value), `mach_msg_option`, `mach_kobject_msg` and `mach_voucher`, all matching
`[0-9a-z_]{1,32}` for `T0 UNSUPPORTED`; nothing changes on that path.

Blocking: one vCPU and no scheduler yet, so a `mach_msg` that must wait returns
`Trap::Block`. The kernel parks the task, asks `Ipc::ready(task, now)` and calls
`Ipc::resume`, which completes the call (a send+receive RPC resumes in its receive half),
or returns `*_TIMED_OUT` after the deadline, or `MACH_RCV_PORT_DIED` when the port died.

## Model decisions

- Names: `((slot + 1) << 8) | generation`; generation starts at 3 and steps by 4 on reuse,
  so a stale name is `KERN_INVALID_NAME`. One name per port per space; send rights merge
  (urefs saturate at 0xffff).
- Dead names are made eagerly when a port's receive right dies; the port is freed once no
  right refers to it.
- Send is all-or-nothing: header rights, then descriptors, are copied in; any failure
  restores the sender's space and the port table exactly (`audit()` and
  `failed_transfer_rolls_back_every_right` check this).
- Header checks follow XNU `ipc_kmsg_copyin_header` order: reply, voucher, destination.
  With voucher disposition 0 the voucher field is carried to the receiver unchanged, as
  XNU does; a voucher right is unsupported; other voucher dispositions give
  `MACH_SEND_INVALID_VOUCHER`.
- Receive: a message larger than `rcv_size` is dequeued and destroyed with its rights
  (`MACH_RCV_TOO_LARGE`, XNU without `MACH_RCV_LARGE`). The trailer is the 8-byte
  `mach_msg_trailer_t` (type 0, size 8).
  The additive kernel API `send_audited` saves eight sender words at
  enqueue. `receive_audited` requests a 52-byte format-0 trailer with
  per-port sequence, effective UID/GID and that snapshot. The all-zero
  kernel audit token carries security token {0, 1} (message.h:722–725). Unstamped
  messages remain queued on audited receive. The additive
  `receive_audited_large` reports the body size without the trailer
  when the buffer is too short and leaves the message queued (Darling
  XNU 45136fd1 osfmk/ipc/mach_msg.c:338–368). Failed copyout preserves
  the sequence and rights. Run `sh kernel/mach/check.sh` for the slot
  reuse, missing identity and short-buffer controls. Layout facts from
  Darling XNU 45136fd1 osfmk/mach/message.h (APSL 2.0).
- Queue limits default to 5. A receive-right holder can set 0–1024 via
  `MACH_PORT_LIMITS_INFO`. A smaller limit preserves pending messages and
  blocks new sends while occupancy meets or exceeds it. The independent
  shared pool of 32 messages still bounds all queues together.

## Divergences and limits (reported, not hidden)

- A failed copy-out of a received message (buffer unmapped or read-only) keeps the
  message queued and reports `MACH_RCV_INVALID_DATA`; XNU's behavior here was not pinned.
- Receiver name table full: `MACH_RCV_HEADER_ERROR | MACH_MSG_IPC_SPACE`, message kept.
- A receive right sent into its own queue (directly or through a chain) is rejected with
  `MACH_SEND_INVALID_RIGHT`; XNU accepts and marks it circular.
- On a body copy-in failure XNU may destroy already copied-in header rights; this model
  restores them. Not verified against XNU.
- A set takes one local name. A receive right can belong to multiple sets.
  Destroying a set removes its links before slot reuse. Moving a receive right
  drops its memberships, and failed transfers roll them back.
- Not modelled: notifications (no-senders, send-once, dead-name, port-destroyed), receiving
  on sets, unaudited `MACH_RCV_LARGE`, out-of-line memory and port arrays, vouchers, priorities,
  message to kernel objects (task-port MIG, needs F05), `mach_msg2` (-47).
- Fixed sizes: 8 tasks, 64 ports, 32 names per task, 32 messages in flight, 4 descriptors
  and 256 inline bytes per message.

## Tests

- `tests/rights.rs` (12): per-task names never cross; stale names; send, receive and
  send-once transfer; uref arithmetic and errors; full queue keeps rights; destroyed port
  gives dead names and destroys queued rights; failed transfer rolls back every right;
  circular chain; too-large receive; failed copy-out; receiver name table full; teardown.
- `tests/explore.rs`: 200 seeded random walks of 400 steps over 3 tasks (random sends
  with random dispositions and descriptors, receives, mod_refs, deallocate, task
  destruction); `audit()` after every step; zero ports and messages after teardown.
- `tests/roundtrip.rs` (5): the two-endpoint exchange below, pinned in `vectors/v0.json`;
  timeouts and wakeups; user-memory faults and header errors; kernelrpc scoped to the
  caller; unsupported paths change nothing.
- `mutants.py`: 22 planted bugs (rollback removed, counts off, no generation bump, no
  dead names, waiter misses death, circular check off, queue limit off by one, deadline
  off by one, target check off, option check off, ...); all must be killed.

Round trip: B holds a send right to A's service port (seeded by the launcher stand-in).
B sends `ping` with a `MAKE_SEND_ONCE` reply right and a `MOVE_RECEIVE` descriptor; A
receives both under new names, replies `pong` over the send-once right with a
`MAKE_SEND` descriptor for the moved port; B sends on that right and A receives on the
moved port; then a one-call RPC (`SEND|RCV`) blocks, A answers, B resumes with the reply.
Reusing the consumed send-once right fails. Both tasks exit with nothing left.

Regenerate the vector only on purpose: `TIROL_WRITE_VECTOR=1 cargo test --test roundtrip`.

## Stubs (test-only)

- `tests/common/mod.rs` `Guest`: stands in for B05 tasks and the launcher (A06 address
  spaces on a host `SliceMemory`) for the model tests. `b05/` runs the same exchange on
  tasks from the real B05 launcher; the guest run replaces both.
- `Ipc::insert_send`: kernel-side seeding of a send right (bootstrap-port style), used by
  the tests as the launcher would. Kept for B05; not reachable from user space.

## Provenance

`PROVENANCE.json`. Interface facts from XNU `xnu-12377.121.6` files (hashes listed there),
read under A11 decision 2; no code or text copied.
