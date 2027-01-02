# L06-5 guest evidence

Claimed on worker/L06-5 for integration/pthread-guest only. The base
5e655906 lacks runtime/libpthread. Use PR #211 at
af357169d3d8585817ec390da8c3783804ee28ca read-only.
The expected bytes are from the L06 spec, pending coordinator I06 capture.

Run `integration/pthread-guest/check.sh` from the repository root with
Rust 1.90.0 (aarch64-unknown-none-softfloat), Python 3, Bash, patch, Git,
LLVM 19 (clang and lld) and QEMU system AArch64 supporting virt-8.2.
A shallow checkout needs access to the pinned commit on origin. The printed
temporary directory retains both launch plans, images and serial logs.

Four workers check their requested QoS, call pthread_once and each yield
inside eight static mutex updates. Main joins and calls pthread_once again.
The counter and QoS fields print only after validation. The once digit is
measured. The spec vector in expected.txt requires one callback, 32 updates,
user-initiated QoS with relative priority -2 and exit 0. The negative build
duplicates the sole callback invocation in a separate sync.c. It must give
exactly the same result except once=2 and fail the positive comparison.

## Worker return

- L06-5, worker/L06-5, base 5e655906. Result SHA and CI row in PR #441.
- Guest spec pass on x86_64 Linux, LLVM 19.1.7, QEMU 11.1.2, Rust 1.90.0.
  [Positive serial](evidence/good.txt) covers seeds 0–99 in one boot
  (31 distinct preemption divisors). [Mutant](evidence/twice.txt) diverges
  at seed 0. Both use probe SHA-256
  `4fd7ffb8d3d3a16729bd8fc60c87909b14680b3435d926ef3e087fa3c3552789`.
- Original Apache-2.0 probe and driver. launch.patch adapts a temporary
  copy of the repository's Apache-2.0 L06 QEMU harness. No SDK, imported
  source, binary or license change. No child requested. Independent rerun,
  I06 reference and merge belong to the coordinator.

## Stubs and limits

C05 tstart plans, binds and loads a thin unsigned arm64 LC_MAIN PIE
with chained fixups. The driver places its 16 KiB frames at their virtual
addresses for L06's flat EL0 harness (MMU off, no permission enforcement).
The test-only L065V000 header adds C05 SP and x0 to L06's entry state.
Each seed restores writable pages, resets K01 and starts at guest dyld.
This uses L06's stub ports, mmap arena and syscall-boundary preemption,
with one TCG CPU. The probe calls __pthread_init for main TSD adoption.
This does not establish production isolation, priority scheduling or Mac parity.
For I06 the source also supports `cc -std=c11 -O1 -o probe probe.c` on
the reference Mac without TIROL. That separate build needs its own identity.
