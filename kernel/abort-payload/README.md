# L03-1 · BSD payload termination

Claim against [the brief](../../first-wave/next/L03-1.md) at 8760202d.
Only this directory is owned here. B02-1 owns chaining.

Minimal gap on this base: set a default B02 TrapFrame's x16 to 521 and
call tirol_bsd::decode(0x56000080, &frame). It yields
Svc(Unsupported(Bsd(521))). Neither tirol_bsd::Outcome::Terminate(6)
nor tirol_traps::Outcome::Terminate(6) exists. B02 RunState only models
Running and Exited. The supervisor needs to retain signal death separately
and consume the task without resuming or emitting EXIT.

## Hook for B02-1

From the supervisor, before B02 handle_svc, pass the saved ESR and the
B02 frame to `tirol_abort_payload::route(esr, frame, cx, live, out)`.
Context carries the caller Pid, launch number, A06 AddressSpace and PhysMem.
Supply a live-PID predicate and an infallible core::fmt::Write serial sink.
See [svc](qemu/src/main.rs) for a working adapter. Chain from above the
crates to avoid a Cargo dependency cycle (this crate depends on B02).

- None leaves the entire frame untouched. Continue to B02.
- Resume returns carry and positive ESRCH for a missing pid. Another live
  pid emits UNSUPPORTED and returns ENOSYS, following B02's convention.
- Terminate { signal } has emitted the records. Reap the task without
  another end record. Preserve the signal separately from the exit code.

The ticket-local diagnostic is `T0 REASON launch namespace code flags=N reason=R`
(decimal integers, R absent or a quoted ASCII-escaped byte string).
Opaque payload bytes are checked and discarded. A short read of either
argument discards the reason. No payload is read for size zero. Flags
are recorded only. A nonterminated description is truncated to 1023
bytes. This diagnostic needs a separate expectation in any strict runner.

## Reproduce

Run `kernel/abort-payload/check.sh` from the repo root with the
[Linux toolchain](../../docs/linux.md). The script checks formatting,
host tests and the [exact serial vector](qemu/expected.txt) five times
plus one instruction-counted boot. The host stops QEMU after END.
Temporary source mutations must expose exit 134, misclassify launch 5
and request payload byte 2049. See [the run log](evidence.txt).

The single-vCPU fixture uses A07 vectors with the MMU off. Only trusted
stackless EL0 assembly runs. A06 checks an identity-mapped 16 KiB data
page in software. Each launch creates a fresh B02 task, frame and A06
space. Dropping the task drops its inline descriptor table. A07 Exit
with a negative value unwinds a killed launch in this harness only.
This demonstrates trap routing, not hardware isolation or a dyld boot.

## Sources

Original Apache-2.0 work. Entry, UART, linker script and build glue
adapted from Tirol kernel/traps/qemu at 8760202d. Probe calling patterns
checked against worker/L03 35352c6 runtime/layout/tools/layout.py and
worker/L02 c000f5a runtime/dyld/guest/dyld.c. No external code imported.
XNU interface facts only (APSL, decisions row 1):
[520/521 prototypes](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/syscalls.master),
[EXIT_REASON_PAYLOAD_MAX_LEN and EXIT_REASON_USER_DESC_MAX_LEN](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/kcdata.h),
[copy and truncation rules](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/kern_sig.c).
