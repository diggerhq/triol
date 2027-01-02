# Ghostty notification delivery

Append this unit to the existing #857 Foundation link. MOD is the native
ui_observation output containing Combine.swiftmodule and the helper
headers. COMBINE is the signed native Combine framework binary from
native_combine.py. Use absolute paths and keep the other Foundation inputs.

```bash
base=$PWD/research/cocotron-appkit/link/swift_foundation
N=$base/notifications
python3 -IB "$base/build.py" "$CACHE" "$RUNTIME" "$T/build" "$SRC" "$OUT" \
    --clang "$CLANG" --thin "$THIN" --source "$N/Notifications.swift" \
    --include "$N/interop" --include "$MOD" --include "$MOD/COpenCombineHelpers/include" \
    --library "$COMBINE"
python3 -IB "$N/check.py" --thin "$THIN" --image "$OUT/Foundation"
```

When combining with #862 and the shared String profile, also pass
`--include "$LINK/swift_url" --include "$LINK/swift_string/shared"`.
The shared header imports TirolURLInterop before the nullability region.
Omit the shared directory for standalone notifications. Use a fresh Clang
module cache per profile, since changing include paths can reuse an old PCM.

Use the same includes for downstream Swift clients. Keep Combine in the
loader closure. The source uses a Foundation extension on NSNotificationCenter.
The pinned darling-foundation 4bca94dd CMake build already includes
NSNotification.m, NSNotificationCenter.m, NSDistributedNotificationCenter.m
and NSLock.m. The synchronous path uses addObserverForName:object:queue:usingBlock:
with no queue, removeObserver:, NSRecursiveLock, Objective-C dispatch and
block copy/release. The two existing Objective-C class imports are separate
from the nine Swift imports.

## Local checks

Use Linux Swift 6.4.2, LLVM 21, clang++ and libstdc++, with the U13 Sources
tree pinned by link/combine.py available in Git and the verified Ghostty
1.4.0 arm64 slice. From the repository root:

```bash
git fetch origin pull/177/head
python3 -IB research/cocotron-appkit/link/swift_foundation/notifications/check.py --thin "$THIN"
```

The Linux client uses a private module name to coexist with real Foundation.
It runs a real OpenCombine sink and a finite-demand subscriber against
NotificationCenter. Cases include direct initialization, bridging, name and
object filters, exhausted demand, cancellation inside receive, repeated
cancellation and sink teardown. An instrumented second build checks for
callbacks after cancellation with a retained center token. Omitting
removeObserver must trigger that check even though downstream is cleared.

The ARM64 diagnostic builds a Combine module from the same MIT OpenCombine
tree and compiles #857 localization and Locale with Notifications.swift.
The declaration-only diagnostic header is for this check alone.
The check compares the matrix with strong ordinal-4 slots 419–423 and
597–600, checks result conventions, and compares the Combine references
against Linux module exports. The native link and guest need separate replay.

## ABI and scope

At 0x100006134 Ghostty passes an Objective-C notification in x0 and the
result in x8. The value initializer at 0x100006b7c takes a name, an indirect
optional Any, and a dictionary word. The publisher call at 0x100085a04
takes a name and sender in x0 and x1, the center in x20 and an indirect
result in x8. The observer uses the center instance supplied by its caller.
The recursive lock serializes delivery and allows reentrant cancellation.

The Objective-C dictionary path supports UTF-8 string keys without embedded
NUL and preserves object values. It skips non-text keys and does not provide
general Swift value unboxing. Linux Foundation supplies its own dictionary
bridge. No Darwin dictionary execution, distributed notification transport,
SwiftUI view update, or guest behavior is inferred from the Linux test.

Original Apache-2.0 implementation and diagnostic declarations. Interface
facts from Swift Foundation and Combine public APIs, darling-foundation
4bca94dd notification and lock declarations and the pinned MIT Ghostty
83fb9562 caller (SurfaceView, InspectorView and TerminalWindow). No SDK or
third-party sources included.
