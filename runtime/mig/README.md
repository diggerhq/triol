# runtime/mig — Mach RPC (MIG) codec and the bootstrap service (F05)

Original `no_std` Rust (`tirol-mig`, no dependencies, `forbid(unsafe_code)`): a bounded
MIG message codec and the first Mach service, **bootstrap check-in / look-up**, served from
user space over F04's Mach messaging. Built on `worker/F04` (PR #29, not merged).

Run: `runtime/mig/check.sh` (fmt, clippy, host tests, aarch64 bare-metal build, vector
shape, planted-bug negative controls). Toolchain: the repository's 1.90.0 plus clippy and
`aarch64-unknown-none-softfloat`.

## Status

Host evidence passes. The **guest** round trip is **blocked**, like F04's, on the EL0
`svc #0x80` → Mach dispatch path (A07/B03). The tests drive the server and clients through
F04's real trap layer (`Ipc::trap`) against A06 address spaces. That is a stand-in, not a
guest run.

## Why bootstrap first

C02's jq profile (`spec/dynamic/profile/jq-1.8.2-macos-arm64.json`) and the C04 import
inventory contain no direct Mach or MIG calls (only `__tlv_bootstrap`, which is TLV setup,
not the bootstrap server). So no service is measured yet. Bootstrap look-up is the one
every launchd-style process starts with. It is a user-to-user MIG exchange, so it works
on F04 today with no kernel change. `task_info` and the VM routines are kernel-object
messages, which F04 rejects (`Unsupported(mach_kobject_msg)`). They need a kernel/mach
hook and are a child ticket.

## Layers

- `wire.rs`: pinned interface facts with their source file: header and descriptor
  layout, dispositions, NDR record, reply id = request id + 100, MIG error codes,
  bootstrap routine numbers (subsystem 400: check_in2 402, look_up2 404), argument order
  and sizes, bootstrap error codes.
- `codec.rs`: `Request::parse` is total over any byte slice. It never panics and always
  lists every right the message carried, even when malformed, so the caller can release
  them. It also has the `Reader` for bounded field reads, reply encoders and the client
  reply parser `parse_reply`, which checks the id, reply form, descriptor type and
  length.
- `bootstrap.rs`: `Server` (at most 8 services, names 1–127 bytes). `handle` checks
  rights first: it must arrive on the bootstrap port over a send right, with a send or
  send-once reply right. Then it checks the routine id, size, NDR, c_string termination
  and arguments. It returns the reply, the rights to release and a *commit* that is
  applied only after the reply was delivered. It also has the client encoders and the
  `check_in` / `look_up` RPCs.
- `port.rs`: the `Mach` trait (four traps) plus `serve_one`: receive, handle, send,
  release, commit. It also has `add_service` and `shutdown`.

## Behaviour

| Request | Reply |
|---|---|
| check_in2 of a declared, inactive name | MOVE_RECEIVE of the service port; service becomes active once delivered |
| check_in2 of an active name | `BOOTSTRAP_SERVICE_ACTIVE` 1103 |
| look_up2 of a declared name | COPY_SEND of the service port |
| unknown name, nonzero instance, or a service whose receiver died | `BOOTSTRAP_UNKNOWN_SERVICE` 1102 |
| look_up2 with pid ≠ 0 | `BOOTSTRAP_NOT_PRIVILEGED` 1100 |
| unknown routine id | `MIG_BAD_ID` -303 |
| wrong port, wrong right type, wrong size, complex body, bad NDR, unterminated name, nonzero flags | `MIG_BAD_ARGUMENTS` -304 |
| no usable reply right, or malformed framing | no reply; every carried right released |

## Decisions and divergences

- Any holder of the bootstrap send right may check in a declared, inactive service. F04's
  trailer carries no audit token, so the owner cannot be checked.
- Only the native little-endian NDR record is accepted. Flags must be zero.
- Dead services are found lazily at look-up: `mod_refs(name, DEAD_NAME, 0)` succeeds
  only on a dead name. There are no dead-name notifications yet (F04b).
- `add_service` makes a send right by sending the port to itself with MAKE_SEND. This
  stands in for the missing `mach_port_insert_right`.
- Modern macOS serves bootstrap over XPC. Tirol's guest uses the launchd-842 MIG wire
  format.
- Declaring services is a server API, not a routine (`register2` is a child ticket).

## Evidence

- `tests/bootstrap.rs` runs over the F04 trap layer. It checks in, looks up and
  exchanges a message on the looked-up right. It covers unknown, active, pid and
  instance errors, and a look-up after the owner exits. It covers a dropped request
  (dead reply port) and an undelivered reply (full reply queue): no commit and no
  leaked right. It checks invalid payloads and that rights in bad requests are
  released. Each test ends with an F04 audit, one server name left, then zero live
  ports and zero messages after every task exits.
- `tests/codec.rs` checks the reply layout and rights checks. It checks every prefix
  and byte corruption of a request: no panic, and the rights are listed. It also checks
  client reply rejection and bounds.
- `tests/explore.rs` runs 200 seeds × 150 random valid and corrupted steps, with an
  audit and a name-count invariant after each, and a coverage check.
- `tests/vectors.rs` pins `vectors/v0.json`, the exact request and reply bytes for L04's
  client stubs. Regenerate on purpose only: `TIROL_WRITE_VECTOR=1 cargo test --test vectors`.
- `mutants.py` plants 20 bugs, among them dropped rights checks, a commit before
  delivery, leaked rights and a skipped dead-name probe. The tests must catch every one.
  Logs: `evidence/check.log`, `evidence/mutants.log`.

## Stubs (test-only)

- `tests/common/mod.rs` `Guest`: stands in for B05 tasks (A06 address spaces on a host
  `SliceMemory`), adapted from F04's tests. Replaced by the guest run.
- The launcher's bootstrap port is seeded with F04's `Ipc::insert_send`.
- The base is `worker/F04` (PR #29, unmerged).

## With L04

L04 (`runtime/libsystem_kernel`) owns the generated client stubs. This crate owns the
server and codec side, and `vectors/v0.json` is the shared wire contract. The client
helpers here exist for tests.
