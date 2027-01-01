# K08 task lifetime review

Run `bash integration/signature-lab/lifetime.sh` with the C06 toolchain,
llvm-nm and the pinned objects for #246 and #78. This experiment supersedes
the runtime part of enforce.patch in its own temporary tree. The original
#250 experiment and pinned C01 driver remain independently reproducible.

1. Apply runtime.patch to e317cdd with only the library files from 49a6036.
   Every consuming lockfile includes the new dependency. The C03 mutation
   runner links the verifier into its scratch tree and checks a clean build,
   then requires a deliberately broken build to be excluded. Each of the
   28 mutations must produce a failed test summary.
2. Run C05, C06 and B06 unchanged. Only then apply task-guest.patch to
   exercise the signed public C06 main in a debug kernel on both layouts.
3. Check the guest PID using two getpid calls per successful task. The first
   task uses PID 41. A missing dependency prevents the second launch from
   publishing state. The next task reuses PID 41 with a fresh generation.
   The last uses PID 42. Old audit-token status reads and stale removals must
   fail while the current status remains readable. Each exit clears the
   slot before releasing the PID. Both boots must return the challenge and
   status 37 for every successful task and leave no open handles or frames.

## Ownership and limits

The concrete verifier borrows the immutable main in the guest store. It
moves into an opaque pending value after preflight and comparison. C05
returns that value only after the protected launch succeeds. The diagnostic
guest publishes it using the B07 task PID. The single-task slot issues
checked monotonically increasing generations for its lifetime. It must
outlive PID reuse. A multi-process kernel will need a shared generation
allocator and synchronized process table before adopting this API.

The status comparison uses the plain ad hoc reference flags recorded in
#78. The experiment calls the verifier's audit-token API from the kernel.
Guest syscall routing, file-backed pager enforcement, entitlement and
Developer ID comparisons, and actual runtime kill evidence remain open.

## Debug stack regression

Carrying the entire verifier inline through the launch return values
hit the EL1 stack guard during Mach-O parsing before the first task ran.
The retained process is now boxed. The check reads linked symbols to
require the original 128 KiB debug stack and 16 KiB guard gap. It then
requires successful debug boots, complete transitions and clean shutdown.
The test does not increase the stack or disable the guard.
