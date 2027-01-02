# Single data representation on NSItemProvider

The Swift extensions use the signed Foundation data registration and load
selectors. A registration retains an escaping sendable autoclosure. Each load
evaluates it in a new task and returns one unit of pending NSProgress to
the Objective-C provider. Export success or failure completes that unit
before delivering the result. Loading returns the provider's progress,
which measures data delivery and does not include asynchronous decoding.
Cancellation, multiple representations and composition are unsupported.
Registration skips incompatible representations. Loading one reports
failure. The Never body is never evaluated.

The import copies NSData before scheduling decoding. Incoming NSError is
retained in TransferProviderError. A Swift export error crosses the
Objective-C boundary as a domain and code. It loses arbitrary Swift payloads.
The interop header describes only the selectors used here. Its sendability
assumptions are that the copied completion block may run asynchronously
and that NSProgress supports updates from the worker task.

## Checks

Run from this directory with Linux Swift 6.4.2, LLVM tools and Python 3.

```sh
swiftc -swift-version 6 -parse-as-library Callbacks.swift CallbackTest.swift -o /tmp/callback-test
timeout 30 /tmp/callback-test
python3 -IB verify.py "$CACHE" "$RUNTIME" "$GUEST" "$FOUNDATION" "$MODULES" \
    "$DARWIN" "$BRIDGE" "$UTI" "$THIN" /tmp/provider-test
```

The first test uses Linux Foundation.Data and Progress. It gates an export,
checks pending and complete counts, checks lazy per-request evaluation and
tests encoding, provider and decoding failures. The second repeats the host
test, then builds a native ARM64 overlay and client. It checks both exact
Swift call sites, ten direct ordinal 16 exports and the negative link with
the original guest Foundation. Nothing is installed or staged.

Use the L15 cache and complete #684 runtime output, the unchanged L04
guest library tree, #689 UTType output and the pinned Ghostty ARM64 slice.
The scratch integrated Foundation and its module are separate inputs.

- DARWIN is #692's swift_data/darwin and BRIDGE is #691's swift_data/bridge.
- Build #692's Foundation sources with the same compiler flags plus
  `-I "$BRIDGE"` and `"$BRIDGE/Bridge.swift"` in both compiler invocations.
  MODULES contains the resulting Foundation.swiftmodule.
- In a scratch copy of the Darling build, extract the final clang link from
  `ninja -t commands src/external/foundation/Foundation_arm64`. Preserve its
  install name, versions, reexports and library paths. Redirect its output
  to a fresh FOUNDATION path, append the combined Data object and
  `"$RUNTIME/install/lib/swift/libswiftCore.dylib"`, then run the build's
  `adhoc-sign --identifier=Foundation "$FOUNDATION"`. Do not update the
  installed framework or its interface. The reference link retained 2,402
  existing exports and added 511. The original Foundation lacks the bridges.

Both standalone native client layouts passed host planning. Native callbacks
have not executed. The original implementation uses the Swift public
NSItemProvider transfer API, the pinned binary's import names and selector
observations in Darling Foundation 4bca94dd. No upstream code is included.
