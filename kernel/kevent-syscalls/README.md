# tirol-kevent-syscalls (K04-1)

Routes Darwin BSD syscalls 369 (`kevent64`), 374 (`kevent_qos`) and 375
(`kevent_id`) from B02's trap frame to K04's call layer
(`tirol_kevent_ext::calls::{syscall, resume}`).

## API

- `route(esr, &mut tirol_bsd::TrapFrame, &mut Ctx) -> Option<Outcome>`:
  `None` for anything that is not `svc #0x80` with x16 in {369, 374, 375};
  the frame is untouched and the caller chains to B02 (`tirol_bsd::decode`).
- `Outcome::Resume`: result written in B02's convention (x0 = value, x1 = 0,
  carry clear; or x0 = errno, carry set).
- `Outcome::Block(Parked)`: park the calling thread on `Parked::id()` (K04's
  `WaitId`); on `Wake::Wait(id)` call `resume(frame, parked, cx)`, which
  re-reads the eventlist through K04's `calls::resume` and may block again.
- Decoding: 369 `(fd, changelist, nchanges, eventlist, nevents, flags, timeout)`;
  374 `(fd, changelist, nchanges, eventlist, nevents, data_out, data_available,
  flags)`; 375 as 374 with a 64-bit workloop id in x0. int arguments use the
  low 32 bits, as the Darwin ABI does.

B02's `Outcome` has no blocking variant, so the router returns its own. How
the real trap path chains the two is the coordinator's call (see the PR).

## Checks

```
./check.sh           # fmt, clippy -D warnings, host tests, host negatives
./check.sh --qemu    # + qemu/check-qemu.sh: six K04 EL0 cases, 5 runs + -icount, negatives
```

Negative controls (cargo features, each must fail exactly the named cases):

| feature | host test that fails | QEMU cases that fail |
|---|---|---|
| `neg-374-as-369` | `kevent_qos_uses_the_qos_layout_and_flags_in_x7` | dispatch_after, read_source, user, unsupported |
| `neg-stale-resume` | `kevent64_blocks_and_resume_rereads_the_eventlist` | mach_source, user |
| `drop-machport-wake` (K04's) | — | mach_source |

Unowned numbers returning `None` is `unowned_numbers_return_none`.

## QEMU harness

`qemu/` is K04's harness (kernel/kevent-ext/qemu at worker/K04 14d7bd10),
with EL0 Darwin calls going through `route`, then B02's `decode` (exit, Mach
range), then F04's `Ipc` methods for Mach traps 18/19/26/28/31.
`qemu/expect/pass.txt` is byte-identical to K04's.

Stubs that remain: harness `svc #0` calls for spawn/join/thread exit/print/
workqueue register/wait (no B02/F04 number yet); read/write/close/pipe/kqueue
served by the harness, not B02 (B02's handlers need a Task/AddressSpace);
Mach traps call `Ipc` methods directly, not `Ipc::trap` (no A06 address space
with the MMU off); `stubs/vectors.S` from K04.

## Provenance

Original code in this repository. `qemu/` derived from K04's harness in this
repository (same license).
