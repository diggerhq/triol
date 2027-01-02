# runtime/xpc — libxpc on Mach IPC (L14)

`tirol-xpc` is Tirol's XPC layer: the XPC object model, the `@XPC` v5 wire format,
connections to launchd-registered services, anonymous listeners and endpoints, fds over
fileports and `xpc_main` for bundled services, all over F04 Mach messages and F05's
bootstrap check-in/look-up (Y01 launchd when it lands).

Darling's libxpc (GPL-3.0-or-later) is pinned through I01 in `third_party/darling-libxpc`
at `42a9518` (spec `import/darling-libxpc.json`, 97 files). It is the reference for the
wire format and the protocol, and the source to build into `libxpc.dylib` once R01 (objc)
and libdispatch exist. It cannot be compiled for the guest today: it is Objective-C on
libdispatch. The Rust here is original (Apache-2.0) and written from interface facts. It
does not translate Darling's code, and an independent Python model (`vectors/model.py`)
reproduces the same bytes.

## Layout

| Path | What |
|---|---|
| `src/object.rs` | `Object` (null, bool, int64, uint64, double, date, data, string, uuid, fd, mach_send, endpoint, array, dictionary) and `Dict` |
| `src/codec.rs` | encoder and bounded decoder; ports grouped by disposition; unsupported types named |
| `src/msg.rs` | Mach framing, polling receive, right release, dead-name check |
| `src/conn.rs` | `Connection` (named service, from endpoint, accepted peer), `Listener` (named, anonymous) |
| `src/service.rs` | `XpcMain` (`xpc_main` as a step loop), `Fileports` seam, `fd_create`/`dup_fd` |
| `src/unsupported.rs` | entry points and runtime gaps reported as `T0 UNSUPPORTED <name>` |
| `tests/xpc.rs` | four tasks on F04's trap layer: launchd stand-in, app, bundled service, fileport stand-in |
| `vectors/v0.json` | pinned message bytes; `vectors/model.py` re-derives them |
| `mutants.py` | 19 planted bugs, each must fail the tests |
| `dylibs.json` | per-dylib licence map for `imports.py dylibs` |

## Check

```sh
runtime/xpc/check.sh     # log: evidence/check.log
```

## Limits (F04 and the missing pieces)

- One port per send disposition per message. More needs an out-of-line port array, so
  fd plus endpoint in one message is `T0 UNSUPPORTED xpc_ool_ports`.
- Messages stay under 256 inline bytes. Data over 0x4000 bytes is `xpc_data_ool`.
- No dead-name or no-senders notifications. Peer death shows up at the next
  poll/send through the dead-name check. A reply that is dropped while the peer stays alive
  cannot wake the waiter.
- No libdispatch: handlers run from `poll`/`step`, and sync sends are built on `poll_reply`.
- Not implemented (named in `src/unsupported.rs`): shmem, out-of-line data, pipes,
  activities, event streams, transactions, peer credentials, file transfer, mach_recv.

## Stubs (speculative start)

- **Y01 launchd**: F05's `bootstrap::Server` plus a fixed list of the app's declared XPC
  services (`DECLARED` in `tests/xpc.rs`) stands in for launchd reading
  `Contents/XPCServices/*.xpc`.
- **Info.plist**: `BundleInfo` is filled in by the caller. There is no plist parsing
  until CoreFoundation lands.
- **Fileports**: a test-only file table in a fourth task (`Files` in `tests/xpc.rs`)
  behind the `Fileports` trait.
- **R01 / ObjC**: not used. The Darling ObjC sources are imported but not built.
