# L01-2 guest evidence

**Blocked at C05 launch preparation.** On 450c7413 the runtime/tlv tree matches
f9fc1432, including the d8–d15 fix. A12 now accepts TLV planning. With the real
C04 protected provider, C05 tstart fails before it writes a launch descriptor.
The first unresolved symbols here are __DefaultRuneLocale (jq) and _pthread_join
(four). Import order may change with the linker. Neither executable reached EL0.

Run from the repository root with Rust 1.90.0 and aarch64-unknown-none-softfloat,
Python 3.10+, curl, clang, lld (both flavors) and qemu-system-aarch64.

```sh
integration/tlv-guest/check.sh --controls
integration/tlv-guest/check.sh
```

The first command exits 0 for the isolated controls. The second repeats them and
exits 1 on the C05 blockers. See evidence.txt for the second command on Linux
x86_64 with unwrapped LLVM 21.1.8 and QEMU 11.1.2, including both SHA-256s.
The verifier fetches jq through the pinned research manifest, builds four in a
temporary directory and checks both descriptors with ttlv. All artifacts are temporary.

## What ran

The cross-build follows fixtures/native's C flags, normal main, LC_MAIN, PIE,
chained fixups and libSystem imports. link.tbd only declares symbols for ld64.lld.
C05 always gets the real guest libSystem. For later I06 capture on macOS run
`cc -std=c11 -D_POSIX_C_SOURCE=200809L -O1 -Wall -Wextra -Werror -o four four.c`
and `./four`. Expect exit 0, empty stderr and expected.txt on stdout. This is
a specification vector, pending Mac capture. Each worker starts at 1000, adds
20000 and its one-based index. The main thread's counter must stay at 42.

The independent K01/F03 run uses L01's ELF driver with its simulated registration,
initial TSD, libpthread adapter, syscall helpers and FP switching. It consumes
jq's TLVB descriptor and the two initialized words extracted from four in image A
(with L01's extra descriptors and zero-fill). The scratch driver adds each worker
index to its own counter and prints the destructor observations in join order.
The baseline must match the entire augmented L01 transcript, including the real
unregistered bootstrap trap. This mixed diagnostic stream is not a T0 gate run.
The scratch runtime mutant copies 8 of 16 bytes. Require all four specific wrong
values, the per-thread FAIL and normal harness completion. No runtime defect found.

## Proposed children

- L01-2-1, C04 (runtime/libsystem) and pthread owner. Resolve the missing jq
  imports and provide pthread_create, pthread_join and __tlv_bootstrap.
- L01-2-2, C05 (runtime/start) with C03 and K01. Register bound TLVs before
  initializers and launch with K01 thread dispatch. Then rerun both Mach-O
  inputs in QEMU and grade their actual guest observations in this verifier.
