# Shared AX provider replay

Host-only check using LLVM 21.1.8 and the existing L04 build of Darling
2e20fd3d. Use the retained text build tree T with the original absolute
object paths in the a599/dbnew, p601/processes, access603 and a614/pb
*.inputs manifests and the two a617/local LaunchServices replacements.
SDK is the strict root with AppKit ed84424b. Use the probe.o produced
before the stock link fails in ax_remote/cross.sh at 3ca30d99. The script
pins that object and all three original framework images. This replay
requires retained build artifacts and a fresh output directory.

```sh
python3 -IB research/cocotron-appkit/link/ax_transport_link/check.py \
  "$T" "$SDK" "$PROBE/probe.o" "$OUT"
```

Both old images must reproduce byte for byte from 11 objects each.
The new link changes only export lists and the LaunchServices input to
HIServices. It checks the same install names and dependency lists, all
old exports and the exact new symbols. Each log records its link command.
With the original inputs, newer minimum versions of libdyld and
libsystem_kernel produce warnings.

- Without direct HIServices the probe loses all four AXUIElement calls.
  Stock HIServices supplies only GetTypeID of those four.
- Keeping stock LaunchServices leaves only __LSCopyAccessibilityPort
  unresolved in AXTransport.c.o. Exposing it yields 43 exports (ce70f304).
- Adding CreateApplication, GetPid and CopyAttributeValue brings HIServices
  to 22 exports (3ead3880). AppKit's ten AX imports and the probe's four
  bind to that same install name. Check-in and lookup both bind to
  LaunchServices. The probe (a36f381d) includes no local AX objects.

## Runtime prerequisites

In the pinned LaunchServices sources, the launchservicesd plist advertises
com.apple.coreservices.launchservicesd.mach. LSDMach.c caches bootstrap
lookup with pthread_once, including failure. Publish the service before
the first client lookup. launchservicesd.m starts XPC and then the Mach
listener before dispatch_main. LSDMachListener.m must check in and service
its serial receive source with audit trailers. Advertising a port alone
does not establish readiness.

AppKit starts the accessibility server via NSApplication and
NSAccessibilityServer. AXTransport.c needs the task audit token, a receive
right, main run loop and a listener thread. LSAccessibility.c sends a
one-way registration with MAKE_SEND. Verify lookup separately because
registration has no acknowledgement. The listener keys records by audit
PID and version, revalidates the task token at lookup, and returns a
COPY_SEND right and version. A death source retires the matching record
and releases its right on cancellation. AXTransport checks replies and
retries an invalid destination once after invalidation.

No daemon or guest is staged. Authenticated cross-task messages, a live
registry and nonempty exported AppKit elements still need end-to-end tests.
