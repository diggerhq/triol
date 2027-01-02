# L16 Swift concurrency dispatch backend

This slice builds an arm64 Mach-O object for inclusion in libswift_Concurrency.
It routes opaque jobs to dispatch's default global queue or main queue. The
dispatch callback consumes the job once through swift_job_run with the generic
executor or the runtime's main executor. No job layout, retain or allocation
is assumed. The caller transfers a live job and must keep its context valid
until execution. QoS, executor overrides and hooks remain integration work.

The private Handoff pairs suspension with checked resume in either order.
Callers own storage through the last call, write the result before resume,
and finish saving state before suspension. Either call can cause immediate
execution on another thread. Duplicate arrivals trap. This primitive does
not expose Swift's continuation ABI or diagnose abandoned continuations.

Delay and deadline issue svc #0x4c16 (B02 v0 expects T0 UNSUPPORTED with
reason svc_19478), then trap if control returns. This needs guest verification.
Other overlays and the remaining concurrency symbols are absent. In particular
a standalone link without the rest of Concurrency is expected to fail:

```sh
clang -target arm64-apple-macos13 -ffreestanding -O2 -Itests/include -c executor.c -o /tmp/l16.o
ld64.lld -arch arm64 -platform_version macos 13 13 -dylib /tmp/l16.o -o /tmp/l16.dylib
```

## Checks on x86_64 Linux

Run `./check.sh` with Clang, LLVM tools and Python 3. It uses R02 headers
when present, otherwise test declarations. Set DISPATCH_INCLUDE to an
absolute include directory to require specific headers. The host C driver
records the callback and drains it manually. It checks both queues, both
arrival orders, 1,000 threaded handoffs and five separate trap processes.
The cross check inspects symbols and instructions without executing Mach-O.

Run `tests/swift.sh` with Swift 6.4.2 for a separate Linux integration test.
A test-only startup hook forwards real global jobs to this backend with
host libdispatch and the host Swift job runner. The probe requires the hook
to fire. MainActor execution may bypass the main hook on Linux. The checked
continuation diagnostic here belongs to host Swift. Compile Probe.swift
without L16_HOST for future reference capture. Neither host check supplies
reference or guest evidence.

Original Apache-2.0 work. Interface sources are Swift's public
[Concurrency.h](https://github.com/swiftlang/swift/blob/swift-6.2-RELEASE/include/swift/Runtime/Concurrency.h),
[Executor.h](https://github.com/swiftlang/swift/blob/swift-6.2-RELEASE/include/swift/ABI/Executor.h)
and R02's dispatch header at 198ffbc. Recheck against L15's final pin.
No upstream source, binaries or SDK files are bundled.
