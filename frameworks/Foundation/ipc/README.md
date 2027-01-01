# N08 Foundation/ipc: NSTask, NSPipe, NSXPCConnection, NSDistributedNotificationCenter

A plain C11 + pthreads engine for Foundation's process and IPC classes, in the
same style as N03's run loop engine. The Objective-C classes are a thin later
layer over it: each method that raises on macOS returns a `tfi_status` here,
with the reason in `tfi_last_reason()`.

Status: host-tested against stubs. Not yet run in a Tirol guest and not yet
compared with a Mac (no Mac in this lane). The merge waits for the real
prerequisites (K11, L14, N03).

## Check

```sh
frameworks/Foundation/ipc/check.sh          # CC=... and OUT=... optional; SAN= to drop sanitizers
```

It builds with `-Wall -Wextra -Werror` and ASan/UBSan, then runs:

| step | what it proves |
|---|---|
| groups | 103 checks over tasks, pipes, coder, secure coding, XPC, distributed notifications |
| positive transcript | a child is run and piped, an XPC service is called through a proxy; output equals `tests/expected/positive.txt` |
| wire vectors | an independent Python model (`tests/grade_vectors.py`) and the C encoder both produce the bytes in `tests/vectors.json`; the C decoder refuses every `reject` vector |
| negative transcript | a reply carrying a class outside the interface's allowed set is refused (error 4101, reply block not run); output equals `tests/expected/negative.txt` |
| unsupported traps | an unimplemented entry point prints `T0 UNSUPPORTED 0 ipc_task_pty` and aborts |
| mutant | a build with `-DTFI_MUTANT_NO_REPLY_CHECK` must fail the negative group, so the negative control can fail |

CI row for `.github/workflows/components.yml` (the coordinator owns that file):

```yaml
{ name: "N08 Foundation/ipc", run: "frameworks/Foundation/ipc/check.sh", apt: "clang python3" }
```

Needs glibc 2.34 or later on the host (`posix_spawn_file_actions_addclosefrom_np`).

## Layout

- `include/tfi.h`: the whole API and the hook tables for missing layers.
- `src/tfi_process.c`: NSFileHandle, NSPipe, NSTask (a reaper thread per task runs
  the termination handler before `waitUntilExit` returns).
- `src/tfi_coder.c`: values, wire v0, class registry, secure-coding checks.
- `src/tfi_xpc.c`: NSXPCInterface, NSXPCConnection, NSXPCListener.
- `src/tfi_distnote.c`: NSDistributedNotificationCenter and a distnoted router.
- `tests/`: stubs, tests, expected transcripts, vectors, the Mac probe in `tests/mac/`.

## Stubs

Every stub lives under `tests/` and is test-only:

- `tests/stub_spawn.c`: **K11 posix_spawn** stand-in, the host's `posix_spawn`
  with close-all-but-0..2 (`POSIX_SPAWN_CLOEXEC_DEFAULT` semantics), chdir, and
  default signals and mask. K11 has not started.
- `tests/stub_xpc.c`: **L14 XPC** stand-in, in-process message channels with a
  delivery thread per side, a listener registry and refusal of undeclared
  services (4099). L14 is PR #224, held.
- `tests/stub_runloop.c`: **N03 main run loop** stand-in, a FIFO main queue
  drained by the test. N03 is PR #278, open.

The engine reaches those layers only through `tfi_set_spawn_ops`,
`tfi_set_xpc_ops` and `tfi_set_main_ops`. A missing hook traps as
`T0 UNSUPPORTED 0 ipc_no_spawn` / `ipc_no_xpc` / `ipc_no_runloop`.

## Behaviour modelled

NSTask: arguments, environment (inherited when unset), current directory,
stdin/stdout/stderr as a pipe, a file handle or the null device; only fds 0-2
reach the child. Exceptions: `task already launched`, `task not launched`,
`task still running`, `must provide launch path`. Launch failures are NSErrors:
missing file → `NSCocoaErrorDomain` 4, no permission → 257, other → 256.
Signal deaths report reason 2 (uncaughtSignal) and the signal number. Suspend
and resume nest.

NSXPCConnection: a remote interface of methods with scalar (`B`, `q`, `d`) and
object (`@`) arguments and at most one reply block. Each object slot has an
allowed class set: its declared class, plus the property-list classes for
`NSArray`/`NSDictionary` slots; `setClasses:` replaces it. The receiver checks
everything it decodes, recursively through collections and object fields:
a class outside the set, a class not registered ("not loaded"), or one that
does not adopt NSSecureCoding is refused.
- An invocation that fails the check is dropped and logged (`tfi_xpc_dropped`).
- A reply that fails it goes to the error handler as 4101
  (`NSXPCConnectionReplyInvalid`); the reply block never runs.
- Service loss: pending calls fail with 4097 (interrupted), the interruption
  handler runs, and the next call reconnects. Invalidation fails pending and
  later calls with 4099. Undeclared services: 4099.
- Synchronous proxies block until the reply or the error.

NSDistributedNotificationCenter: observers by name and object (either may be
nil), userInfo must be a property list, posting to every process's observers
through distnoted. Suspension behaviours Drop, Coalesce, Hold and
DeliverImmediately, and `deliverImmediately:` on post. Delivery runs on the
main run loop through N03's hook.

## Wire v0

Tirol's own format, not the Mac's (NSXPCCoder's format is not reproduced).
Little-endian. Message: `"TFX0"`, u8 kind (1 invoke, 2 reply), u64 sequence;
an invoke adds a u32-length selector and u8 wants-reply; then u32 count and the
values. Value: u8 tag then body:

| tag | kind | body |
|---|---|---|
| 0 | nil | none |
| 1 | BOOL | u8 0 or 1 |
| 2 | scalar int | i64 |
| 3 | scalar double | f64 |
| 4 | NSString | u32 length, UTF-8 (validated, no surrogates or overlongs) |
| 5 | NSData | u32 length, bytes |
| 6 / 7 | NSNumber int / double | i64 / f64 |
| 8 | NSDate | f64 seconds since 2001 |
| 9 | NSNull | none |
| 10 | NSArray | u32 count, values |
| 11 | NSDictionary | u32 pair count, key, value, ... |
| 12 | other object | u32-length class name, u32 field count, (u32-length key, value)... |

Limits: depth 32, message 1 MiB; no nil or scalars inside containers; trailing
bytes are refused.

## Unknowns (Mac wins)

`tests/expected/*.txt` are hand-derived; `tests/mac/README.md` says how to capture
the Mac's. Open questions are listed in `PROVENANCE.json`, chiefly the default
classes for collection slots, the handler order on interruption, distnoted's
service name and protocol, and how a non-plist userInfo is refused.

## Not implemented (trap as T0 UNSUPPORTED)

`qualityOfService`, pseudo-terminal stdio, `readInBackgroundAndNotify`,
`NSXPCListenerEndpoint` connections, code-signing requirements, and
sandbox-limited distributed notifications.

## Integration risks

- L14's channel carries messages under 256 inline bytes and no out-of-line data
  over 0x4000 bytes yet; N08 messages can exceed both.
- ThreadSanitizer could not run in this sandbox (the kernel refuses the
  personality call); ASan and UBSan are clean.
