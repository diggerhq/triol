# Remote AX window round trip

This test exercises the AppKit boundary used by AXRemoteFrame. It requires
a window server, two processes, a functioning LaunchServices AX port
registry, cross-process Mach requests and a real remote element provider.
It does not boot WebKit or supply a substitute class or token codec.

## Run

With unwrapped LLVM 21.1.8, the populated Darling 2e20fd3d header SDK,
an ARM64 link root with the real providers and an absent output directory:

```sh
./cross.sh "$HEADERS" "$ROOT" "$OUT"
```

Run the resulting executable by absolute path on the target in a GUI
session authorized for AX requests. It starts its own child. The child
publishes a titled window, finishes AppKit startup, exports that window
with +remoteTokenForLocalUIElement: and sends only the returned bytes
through a pipe. EOF delimits the data. The child serves its main run loop.
The title contains the actual child PID. No token contents are logged.

The client finds the same window through AXWindows, verifies its PID and
title and reads AXRole. Separately it imports the opaque NSData before
registration, verifies -processIdentifier, checks role and title through
the proxy and requires rejection of empty data. Registration follows
the main-frame UI order. The client terminates and reaps only its own
child, then repeats both role reads before unregistering. An ordinary
AX error of invalid element or cannot complete with no value shows that
the old reference no longer answers. This alone cannot prove safe PID
reuse. The proxy must return nil. A missing class, denied AX request,
timeout or failed ordinary lookup cannot pass. Only exit zero passes.

## Observed boundary

Compiled the probe for arm64-apple-macos14. Local strict link failed first
on missing AppKit in the compile-only root, which also lacks Foundation,
ApplicationServices, CoreFoundation, libobjc and libSystem. No live or
post-exit result. The C05 pipe profile in runtime/start/README.md lacks
signal delivery and cross-process Mach messaging. A complete link alone
would not establish the runtime prerequisites.

The existing 1,113 ARM64 objects import the class in two places.
[Darling WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source)
WebCore/accessibility/mac/AccessibilityObjectMac.mm:511–530 exports the
parent wrapper, optionally sets accessibilitySetPresenterProcessIdentifier:
on its own wrapper, and calls -initWithRemoteToken: with the returned data.
WebAccessibilityObjectWrapperMac.mm:2152 compares +class via isKindOfClass:
in a test-only hit test. AXCoreObjectCocoa.mm:332,444 reads role description
and role via accessibilityAttributeValue:.

WebKit/Shared/WebCoreArgumentCoders.serialization.in:9153 carries opaque
bytes on Mac. WebViewImpl.mm:3793–3856 imports the web child before PID
registration, unregisters by the proxy's PID and exports the UI view and
window. WebPageMac.mm:153–174 exports a WKAccessibilityWebPageObject,
and lines 442–465 install remote parent, window and top-level relationships.
WebRemoteFrameClient.cpp:148–171 sends the parent token through WebPageProxy
and registers the reply PID before completing the subframe bind.
WebPageCocoa.mm:512–537 returns a separately exported token and getpid().
The initializer receives no PID argument in either path.

[Cocotron 28b9a60d](https://github.com/darlinghq/darling-cocotron/blob/28b9a60d/AppKit/NSAccessibilityRemoteUIElement.m)
returns empty data and nil. Tirol's forwarding.py omits this class.
[HIServices 2e20fd3d](https://github.com/darlinghq/darling/tree/2e20fd3d/src/frameworks/ApplicationServices/HIServices/src)
HIServices.c:1784,1844 returns NULL from both remote token helpers. ARM64
disassembly of both units confirms the unconditional nil/NULL returns.
AXCodec.c:215–220,561 encodes a server-local element number and requires
PID and process version from the transport to decode it. That number
alone cannot identify a remote element.

The smallest provider needs a real export/import pair that binds a live
element to its serving process instance, plus proxy attribute forwarding
and invalidation. Start by demonstrating the ordinary AX control on a
two-process runtime. Check a real nonempty export there before adding a
class to AppKit. This test provides no WebCore link credit.

Original Apache-2.0 test. API and lifecycle references include the above
pinned sources and Cocotron tests/appkit-accessibility-server.m. No
external implementation or generated binary is included.

## Populated SDK follow-up

The SDK owner reported four remaining undefined symbols for the strict
link of cc5b41c9. All four are ordinary HIServices controls. Compiling
the following pinned Darling 2e20fd3d units for arm64-apple-macos14
with the header flags in cross.sh and inspecting llvm-nm -gjU and -uj
confirms the definitions and dependencies under
src/frameworks/ApplicationServices/HIServices/src.

* AXUIElement.c:66,88,116 defines AXUIElementGetTypeID,
  AXUIElementCreateApplication and AXUIElementGetPid. They need
  pthread_once and CoreFoundation runtime registration, allocation
  and type checks. An application reference can carry a PID for a
  nonexistent process. Reading it establishes no liveness.
* AXRequests.c:44 defines AXUIElementCopyAttributeValue. Its request
  wrapper calls AXTransport.c:721 axRequest and publishes the output
  only on success. The remote branch needs LaunchServices port lookup
  and PID version, AXCodec.c value encoding, Mach reply rights, a
  bounded send/receive and authenticated sender trailers. The local
  branch bypasses that transport. The two-process control matters.
* Whole-object imports also include CoreGraphics window queries and
  focus, AXValue, AXTextMarker and AXNotifications. AXTransport startup
  needs task_info flavor 15, a receive right, CFRunLoop, pthreads and
  _LSCheckInAccessibilityPort. LaunchServices LSAccessibility.c sends
  a MAKE_SEND descriptor to lsd and returns a port and version on lookup.

Resolving these imports would allow the ordinary control to link. The
class binding supplies no evidence of a usable token or post-exit behavior.
