# K14-1 guest evidence

Claimed by worker/K14-1 (cs_wnjg97fwardzzfnb) against 127b4d3.
[Brief](../../../first-wave/next/K14-1.md). The coordinator owns the brief.
The byte reference below is derived from K14 vectors/raw-session.txt.
Mac capture is pending.

## Rerun

From the repo root run `kernel/tty/guest/check.sh`. Use the repository Rust
toolchain and target, Python 3.10+, clang, lld and QEMU with virt-8.2. Builds
are offline in a temporary directory. See evidence.txt for the builder, binary
SHA-256s and complete serial streams (Python bytes literals). Compare against
reference.json, frozen before the first boot in 4322ef4, not a golden kernel
address or toolchain-specific hash. Each pair is exact output followed by hex
input. No sleeps, newline conversion or echo filtering.

* raw saves the 72-byte termios, applies raw flags with TIOCSETAF, reads
  a, Ctrl-C, Ctrl-Z, Ctrl-backslash, up arrow and CR individually, then restores.
  A subsequent read must yield hix and LF after DEL edits hixt. Echo, CRLF
  processing and the raw LF are visible independently on serial.
* job forks, puts the child in its own foreground group and waits. The child
  checks foreground ownership and prompts before the driver sends 03.
  The parent checks termination by SIGINT and reclaims the console. The
  negative build changes only the group lookup in K14 Ttys::input in a
  temporary copy from foreground group to session ID. It boots the same job
  image and must fail the normal comparison with the exact shell-hit panic.
  Timeout, broken startup and other panics fail the check.

## Scope and stubs

C05 tstart, dyld, libSystem write/exit, B08 and K14 run from repository
sources. The two thin arm64 LC_MAIN executables use the SDK-free C05 link
recipe, including its __LINKEDIT rounding. Additional BSD calls use bsd.S.
C05's stock harness returns ENOSYS on the very first ioctl (54). Reproduce
with `STOCK=1 kernel/tty/guest/check.sh`. The raw probe exits 10. This is a
harness limitation. No K14 defect observed.

The test build inserts bridge.h in a temporary copy of C05's harness and
increases EL1 stack space for Ttys. This is a single CPU, polled PL011,
console-only adapter with a logical clock and 128-byte staging buffers.
K14 owns termios, echo, editing, jobs and signal selection. The harness
supplies the session leader (10, SIGTTOU suppressed), one child (20), and
default SIGINT termination for singleton groups. It saves the child's frame,
FP state and writable pages at fork, switches at wait4, and restores the
waiting shell on child SIGINT. A shell hit is fatal. No production scheduler,
general signal delivery, VM fork or VFS integration is claimed.
Proposed K14-1-1 after F06 integration: replay these vectors through the
integrated kernel's BSD dispatch, replacing the cooperative process adapter.

## Mac reference pending

Coordinator command on native arm64 macOS: `kernel/tty/guest/mac-capture.sh`.
It builds the same C probes with normal cc and system interfaces, runs each
on a new controlling PTY and prints hashes and observations. Preserve any
differences separately. These builds are distinct from the QEMU artifacts.

Original Codex-generated work for Tirol, Apache-2.0, 2027-01-01. Interface
facts from K14 vectors, C05 and Darwin BSD conventions. No SDK inputs in
the guest build, imported third-party source or redistributed binaries.
