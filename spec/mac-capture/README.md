# I06 • Mac reference capture

Expected behavior from the positive cases in planning/tasks.json. These are
probe requirements, not observations. Each failed invariant exits nonzero.

| Root | What the Mac program must observe |
| --- | --- |
| L01 | Four simultaneous threads start with the TLS initializer and retain distinct writes. |
| L06 | For seeds 0–99 the static mutex protects the total, once runs once and workers read back requested QoS. |
| K03 | A bad access reaches the Mach handler before SIGSEGV, both identify the fault page. SIGALRM follows. Preserve numeric codes. |
| K11 | A shell-free self-spawn redirects a pipe, reports the correct process identities via proc_pidinfo and exits with the expected status. |
| K14 | A scripted terminal sends a key and literal ^C in raw mode, then ^C signals the foreground reader after restore. |
| R01 | Category dispatch, protocol conformance and dynamic resolution work. A weak reference clears on pool drain. |
| K06 | Loopback TCP, UDP and Unix peers exchange payloads. The Unix receiver can use a passed fd. |
| K04 | dispatch_after and a dispatch_source timer both fire. This covers I06’s timer subset only. |

## Run

On Linux with Python 3.10+, cc, glibc, loopback and /dev/pts, run
`spec/mac-capture/check.sh` from the checkout. The temporary session tests
the real build and capture commands, the full transcript vector, overwrite
refusal, an appended binary byte and a freshly compiled timestamp emitter.
The Linux profile skips QoS, Mach and proc_pidinfo, compiles the C branch
of R01.m (unsupported), and uses usleep/timerfd for K04. It cannot supply
Mac evidence.

In one authorized arm64 Limrun macOS session with Command Line Tools and
Python 3.10+, the coordinator runs from the clean checkout, outside a debugger:

```sh
set -eu
session="$(mktemp -d)/I06"
python3 -B spec/mac-capture/build.py "$session"
python3 -B spec/mac-capture/capture.py "$session"
cat "$session"/capture/*.txt
```

Keep build.json (v=0, OS, architecture, compiler and Python versions, commands,
source and executable hashes) with the transcripts outside Git. For each
root, the coordinator verifies the SHA-256 again and uploads only the exact
`$session/<ticket>` executable to Modal Volume `tirol-reference` at
`<ticket>/<sha256>`. Never overwrite an existing reference or upload Linux
outputs. The kit has no network dependency beyond local probe sockets.
Treat the private session and build manifest as trusted. On a failed check,
retain diagnostics and start a fresh session.

## Transcript v0

One `capture/<ticket>.txt` per binary, printable ASCII with LF endings.

```text
v=0 profile=<mac|linux-dry-run> ticket=<ticket> sha256=<64 lowercase hex>
<probe stdout>
```

Replay the same binary as `./<ticket>` in the session directory with no
arguments, LC_ALL=C as the entire environment, null stdin, empty stderr,
no persistent file effects and exit 0. K14 supplies its own PTY and input.
Capture checks the executable digest around each of two invocations, with
15 seconds per invocation, then checks the set again before publication.
Only CRLF becomes LF. The programs compare identities and addresses before
printing roles, report TLS in index order and omit elapsed times and ephemeral
ports. K03 retains signed decimal exception and signal codes in delivery
order. Its thread exception port declines the access so SIGSEGV can follow.
Compare the body byte for byte against the native capture. A mismatch,
timeout or unsupported Darwin API needs investigation before grading.

Original Apache-2.0 probes based on the root tickets and public POSIX,
Darwin Mach exception, libobjc, pthread, libproc and dispatch interfaces.
No third-party source, captured output or binaries are inputs to Git.
