# Y03 system/notify: notifyd, distnoted and pboard

`tirol-notify` is a `no_std` + `alloc` Rust crate with three Mach servers for the Tirol runtime, written over F05 `runtime/mig` and tested over the F04 `kernel/mach` model:

| Server | Service name | Protocol |
|---|---|---|
| `notifyd` (`src/notifyd.rs`) | `com.apple.system.notification_center` | The real `notify_ipc` MIG subsystem 1000, `NOTIFY_IPC_VERSION` 3 |
| `distnoted` (`src/distnoted.rs`) | `com.apple.distributed_notifications@Uv3` (unverified) | Tirol v0, msgh_id 7100.. (the macOS protocol is closed) |
| `pboard` (`src/pboard.rs`) | `com.apple.pasteboard.1` (unverified) | Tirol v0, msgh_id 7200.., with ownership, change counts and promises |

`src/wire.rs` documents every message. `src/client.rs` is a small client side used by the tests and meant for the later libnotify / Foundation shims.

## Status

| Gate | Result |
|---|---|
| Host tests over F04 (24 tests), clippy, fmt, aarch64 `no_std` build | **pass** (`evidence/check.log`) |
| Independent Python model vs Rust over F04 (`vectors/v0.json`, 6 scenarios) | **pass** |
| Planted bugs (`mutants.py`, 23) | **23/23 killed** |
| Guest run graded against the reference profile | **blocked**: no guest userland, no reference profile and Y01 `system/launchd` is not on main |

Host results are not guest evidence. Nothing here claims the guest gate.

## What the tests show

- `notify_post` from one process reaches tokens registered in two other processes (Mach port tokens get an empty message with `msgh_id` = token; check tokens flip once).
- Negative control: a post to a name nobody registered is caught (`NOTIFY_STATUS_NO_NID`, name id `UINT64_MAX`, an `Event::Posted` with zero matches); distnoted reports `matched: 0` likewise.
- pboard: data written eagerly (300 bytes, three chunks) is still readable after the writing process is killed. A promised type whose owner quit reads as nil, including an owner that quits while a read waits on it. A promise is asked for once and then kept. Only the current owner may add, and a stale change count is refused.
- Unimplemented entry points trap as `T0 UNSUPPORTED <what>` through `Host::unsupported` and answer `MIG_BAD_ID` when a reply is possible: `notify_<routine>` (e.g. `notify_dump`, `notify_register_signal_2`, `notify_register_fd_2`, `notify_monitor_file_2`, `notify_regenerate`, the common-port and filtered routines), `notify_msgid_<id>`, `dn_msgid_<id>` and `pb_msgid_<id>` for ids outside the subsystems.

## Divergences from macOS

- No shared-memory check slots: `register_check_2` replies size 0 and slot `u32::MAX`, so clients must use `notify_check` by IPC.
- Dead ports are found lazily, when a send fails or `pboard::reap` polls promise ports (F04 has no dead-name notifications).
- `suspend_pid` / `resume_pid` work only for the caller's own pid (no uids yet; others get `NOT_AUTHORIZED`).
- The MIG `c_string` layout (offset 0, count including the NUL, bytes padded to 4) and the reply layouts are inferred from `notify_ipc.defs` and not checked against a Mac.
- distnoted and pboard use Tirol v0 protocols; their wire shapes are original.

## Stubs

- **Y01 launchd**: the tests use F05's `tirol_mig::bootstrap::Server` (check_in2 402 / look_up2 404, shaped as PR #194's interface) in `tests/common/mod.rs` as launchd at process 0. Replace it with `system/launchd` once Y01 merges.
- **Audit trailer / sender pid**: F04 carries no audit trailer, so `Host::sender(port)` stands in. The harness stamps the sending pid for each watched server port when a send grows that port's queue, and asserts if it cannot.
- **Process start**: processes are F04 tasks given a bootstrap send right with `insert_send`; there is no exec or spawn.
- **Process death**: `World::kill` destroys the task; `kill_when_idle` kills one at the first idle point of the run loop, to test an owner quitting mid-read.

## Commands

```sh
system/notify/check.sh      # fmt, clippy, tests, aarch64 build, vector model, mutants
```

Needs Rust 1.90.0 with the `aarch64-unknown-none-softfloat` target and Python 3.10+. No network.

## Sources

Interface facts (routine ids, status codes, IPC version, delivery message shape) come from Apple Libnotify-348.100.7 at commit 715d461 (APSL-2.0), read only; hashes are in `PROVENANCE.json`. No upstream text or code is included. Everything here is original Apache-2.0 work.
