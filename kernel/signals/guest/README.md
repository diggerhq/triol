# K03-1 guest evidence

Claimed by cs_3w1q8h3jn61e5tva on worker/K03-1 for
[first-wave/next/K03-1.md](../../../first-wave/next/K03-1.md).
Base 450c7413738317d6ad8c0c237d7404d1be09dd47 lacks K03.
Read-only #214 pin be27ce09e8ce8ffd712ef4a7ed5cfb44de232450.

## Reproduce

From the repo root run `kernel/signals/guest/check.sh`. Needs Git, Python
3.10+, Clang and LLD with Darwin support, Rust 1.90.0 with
`aarch64-unknown-none-softfloat`, and QEMU system AArch64 with virt-8.2.
A shallow checkout needs access to origin for the pin until K03 lands.
With K03 present the script instead exports the committed HEAD version.
All generated images and harness edits live in a temporary directory.

The [spec expectation](expected.txt) is based on the K03 brief and the
[pinned K03 model](https://github.com/diggerhq/triol/blob/be27ce09e8ce8ffd712ef4a7ed5cfb44de232450/kernel/signals/reference/mac-el0.txt).
An unmapped load should reach the task exception port first. The server
receives mach_exception_raise (2405), EXC_BAD_ACCESS (1), KERN_INVALID_ADDRESS
(1) and 0xdead0000. Its KERN_FAILURE (5) should cause SIGSEGV (11),
SEGV_MAPERR (1) at the same address. The handler advances the saved PC
by one instruction. ITIMER_REAL then triggers SIGALRM (14, expected
si_code 0 from K03's process post) and sigsuspend returns EINTR.
The timer is armed after SIGSEGV, so this tests Mach first refusal,
not priority between two pending BSD signals.

## How it runs

- `build.sh` follows fixtures/native's C11 -O1 LC_MAIN/libSystem approach
  using C05's SDK-free Linux cross-link and __LINKEDIT rounding.
  `probe.c` and `traps.S` run as a thin arm64 Mach-O. C05 tstart prepares
  the executable, interpreter, libSystem, store, handoff and argument stack.
- Stock runtime/start/harness/kernel.c serves only exit, write and getpid.
  `adapter.py` imports C05's final pages and permissions into K03's K02 VM,
  starts dyld with C05's PC, SP and x0, and starts a second thread at the
  executable's _server symbol. The server and both handlers write 32-byte
  records to fd 1. The harness checks exit came through libSystem.
- `verify.py` checks the whole serial stream, clean QEMU shutdown and
  teardown on each of 20 independent TCG boots. The negative build posts
  the fault before Mach triage and defers the raise until sigreturn.
  It must diverge exactly as specified and still exit cleanly.

## Worker return

[Recorded run](evidence.txt) includes SHA-256s, the first normal transcript,
the 20-run verdict and the mutant transcript. Linux x86-64, clang/lld 21.1.8,
rustc 1.90.0, Cargo 1.99.0, Python 3.12.3, QEMU 11.1.2. Debug ELF hashes
include temporary paths. All 20 matched. The mutant delivered 11 before
the task raise and was rejected. No Mac observation yet. I06 owns the
separate native capture. These guest bytes depend on harness port names.

Inherited K03 test doubles cover process state, fixed Mach rights and
message routing, cooperative thread creation, virtual timer and zeroed
NEON state. The probe supplies its own signal trampoline. The adapter
only supports this fixed launch profile. No general IPC or scheduler claim.
Original Apache-2.0 work using the repository's K03 ABI, probe wire
format and C05 descriptor. No SDK, external source or binary added.
