# I05-3 job-control audit

Claimed on worker/I05-3 against 127b4d32509fc10c1ce8476beb4719bcc7a9f869.
[Brief](../../first-wave/next/I05-3.md). K14 is merged. Read-only snapshots
of K03 #214 (be27ce09e8ce8ffd712ef4a7ed5cfb44de232450) and K11 #323
(b3682d644f779e6bca9c3893c839aace2f03e84b) are for source review only.

## Reproduce the gap table

Run `integration/jobctl/check.sh` from the repository root on Linux with
Python 3.10+, Cargo/Rust 1.85+, Clang, ld64.lld, ld.lld, sha256sum and
qemu-system-aarch64 supporting virt-8.2. [Output](evidence.txt) was taken
with Clang 21.1.8, Rust 1.99.1 and QEMU 11.1.2. All builds are temporary.

[All 26 cases](gaps.md) hit ENOSYS. The minimal pipeline failure is case
`r` in [probe.c](probe.c), a single `pipe()` (x16=42, svc #0x80).
Expect two different descriptors in x0/x1. Observe carry set, x0=78,
exit 178 via libSystem. Even a shell with no tty needs this call.
The C05 test kernel's `serve` in runtime/start/harness/kernel.c implements
only exit, write and getpid. It emits no T0 UNSUPPORTED. This measures
that launcher, not every kernel configuration.

The verifier uses a thin arm64 LC_MAIN executable linked to C04 and started
by C05 dyld. The Linux cross-build follows runtime/start's link flags and
16 KiB linkedit rounding. Direct BSD calls isolate kernel dispatch from
missing libc wrappers. Each row boots twice on one TCG CPU. Stock serial must
match the expected status and trap count. A temporary diagnostic build
prints MISS with x16 and x1 (x2 for wait options) at the ENOSYS branch.
Removing that line must recover the stock transcript. The getpid control
must exit 0. A claimed pass over either a real ENOSYS or a synthetic
unsupported record followed by success must fail.

## Source audit by key

Checked main again at 919d184d09f91a974b616b9be81dac6490956789.
K11 landed via #422 with the same kernel/spawn tree as #323. K03 was
still open. K11-3 #426 at db7b7c7057d9bd1c3b78e0fb8be094e353052d79
adds a separate kernel/bsd-proc router. None changes C05's serve.

* a–c. K14 src/jobs.rs and K11 Spawner each track session and group
  membership. K11-3 routes setsid and setpgid. Its dispatch list lacks
  getpgrp. The two models need a common source of membership.
* d–f. K14 src/dev.rs handles both four-byte group ioctls. The tc functions
  in the guest are local ioctl adapters. No controlling tty is installed.
* g–l. These test group addressing with kill(-20, sig), with no group
  fixture yet. They establish dispatch only. SIGCHLD normally goes to
  the parent. K14 emits group events for line discipline and background
  access through Signals. K03 src/sys.rs rejects pid <= 0 as kill_pgrp,
  and F06 kill returns kill_group. No delivery or SIGCHLD wakeup is proven.
* m–p. waitpid uses wait4. Both variants include WNOHANG. F06 src/lib.rs
  rejects flags beyond WNOHANG as wait_options and group selectors as
  wait_pgrp. The job scenarios need actual child state changes.
* q. K03 sigsuspend sets the mask, arranges EINTR and blocks. A wakeup
  requires scheduler and pending signal integration.
* r–t. F06 provides pipe, dup2 and set_cloexec. K11-3 routes pipe but
  omits dup2 and fcntl. The probe sets FD_CLOEXEC then checks F_GETFD.
* u–w. K11 handles spawn and execve via Lifecycle. K11-3 routes both.
  fork is absent from that router. Exec targets the same probe in mode 0.
* Z/B/P. Each stops at pipe before fork. Z requires a PTY driver to send
  ^Z on READY, checks WUNTRACED, reclaims and restores the foreground
  group, sends SIGCONT and checks WCONTINUED. B requires SIGTTIN before
  foreground input. P checks byte transfer, EOF and both statuses (3, 7).
  The K14 jobs tests run separately on the host with a signal log.
  Changing the console destination to the session leader in a temporary
  copy must fail ctrl_c_goes_to_the_foreground_job_only on SIGINT.

## Reference pending

Coordinator only, on an authorized arm64 Mac in this directory, run
`python3 capture.py` and retain stdout privately. This builds the three
scenarios with system cc and a PTY. The reference uses native libc and
is a separate behavioral comparison. No frozen Mac image or Mac results
are included. Linux PTY smoke tests of that driver are host checks only.

Original Apache-2.0 probes. Interface assumptions come from docs/contracts.md,
spec/arm64, the above source pins and Darwin BSD conventions. No SDK files,
upstream implementation sources or generated executables are included.
