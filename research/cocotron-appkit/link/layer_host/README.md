# CALayerHost for the CPU QuartzCore research build

Only local, main-thread, synchronous model-tree drawing. The host takes
a live CAContext ID, pulls the current root on each explicit render and
draws it in the existing CALayer contents pass. It does not reparent the
tree. A context retains its root. The non-owning registry unlinks before
releasing the root on invalidation or final release. The host retains the
root only over a draw. IDs have a randomized start and are never reused
within this process. They are not credentials or cross-process handles.
Confine creation, mutation, rendering and release to the main thread.

## Demand and ownership

Interface observations from [Darling WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source)
and [Cocotron 28b9a60d](https://github.com/darlinghq/darling-cocotron/tree/28b9a60d5d16a137d6b40a1af7a3089982e2924c/QuartzCore).
The code here is original Apache-2.0. No upstream source is included.

* WebCore/platform/graphics/cocoa/WebCoreCALayerExtras.mm:84–93 is the
  sole direct class use in WebCore. The CALayer category sends +layer
  (autoreleased), debug -setName:, -setContextId: and -setPreservesFlip:.
  PAL's QuartzCoreSPI.h:220 also declares inheritsSecurity, unused here.
  The class import alone does not prove setter support.
* WebKit/Platform/cocoa/LayerHostingContext.mm:52–156 owns the context.
  On Mac it disables CGS connections, calls +remoteContextWithOptions:
  with kCAContextCIFilterBehavior, caches contextId and assigns the root.
  The consumer can receive only an ID. PageClientImplMac.mm:614–635
  requests NO. RemoteLayerTreeHost.mm:503 forwards a transaction flag.
  The local producer here implements the separate +localContext SPI.
  It cannot replace the WebKit producer.
* Cocotron's CALayerHost.m:321–339 stores even an unknown ID.
  Its frame placement at 421–432 mirrors the position on flipped hosts
  while keeping the image upright. We use that convention for NO.
  Cocotron has no preservesFlip setter. YES keeping the inherited flip
  is a local assumption, unverified against macOS. Only untransformed
  roots with ordinary frame/bounds geometry and vertical flips are in
  scope. No autonomous invalidation, fence or presentation service.
* ../cpu_quartz.py drops CAContext, CALayerHost, CARemoteLayer and
  CARenderer. The CPU CALayerContext in ../cpu_quartz.m owns its own
  bitmap and root. It cannot look up a remote CAContext ID. Its render
  calls CALayerRender.m:201–290, which invokes _renderContentsInContext:
  inside the layer's clip before sublayers. The override uses this
  hook. Zero, unknown and invalidated IDs yield no hosted pixels.

**Remote hosting is unsupported.** Cocotron CAContext.m and
CALayerHost.m require bootstrap registration/lookup, Mach receive and
send rights, sender credential checks, dispatch sources and dead-name
notifications, CARemoteContextProtocol subscriptions, double-buffered
IOSurface port transfer and GL rendering/texture binding. The CPU
provider lacks that producer, transport and compositor path. A remote
constructor, CGS setup, color spaces and fence SPI are not supplied.
Do not enable a remote path based on this class being present.

## Checks

On Debian trixie with clang, gcc, libgnustep-base-dev, libcairo2-dev and
pkg-config, from this directory:

```sh
./check.sh
ASAN_OPTIONS=detect_leaks=0 CFLAGS=-fsanitize=address,undefined ./check.sh
./cross.sh "$HEADERS" "$OUT"
```

The first two passed on Clang 19. Linux uses a test-only NSObject layer
adapter and Cairo. A two-pixel stripe in a 4×4 bitmap starts at row 0.
With a flipped parent it moves to row 2 for NO and row 3 for YES. A
scratch mutation ignoring preservesFlip failed the pixel assertion.
The same test checks replacement, direct and indirect cycles, recovery,
zero/unknown IDs, stale IDs after invalidation and pool drain, and root
release. It exercises the local provider, not a real remote session.

The last command uses LLVM and an absolute Darwin header sysroot.
It passed with the Darwin libc headers from Zig 0.14.0-dev.2456.
It checks the ARM64 client import, class definitions, CALayer superclass
imports and method metadata. LayerHost.h declares only the needed ABI,
using the non-fragile Objective-C runtime. The target has no test adapter.

For the strict builder add **only** $OUT/LayerHost.o to the CPU QuartzCore
object list, retaining CALayer.m.o and CALayerRender.m.o. Keep the
existing providers and strict undefined checks. Compare the resulting
exports against the original and link $OUT/test.o separately as a client
of that image, CoreGraphics, Foundation, libobjc and libSystem. Its
target path uses CGBitmapContext. Native y=0 lands at memory row 3
on the SDK builder. The native client translates by four and reverses y
before applying the parent geometry transform so the same pixel oracle
applies to both backends. The SDK builder reported status 0 on both
signed layouts with this correction in scratch and the unchanged
provider. This does not verify remote hosting or a WebCore launch.
