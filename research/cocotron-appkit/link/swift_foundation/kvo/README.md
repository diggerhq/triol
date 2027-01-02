# Swift Foundation KVO for Ghostty

Original Apache-2.0 implementation from public KVO and Swift key path interfaces.
Ghostty 83fb9562 uses initial + new for effectiveAppearance (AppDelegate)
and new for windows and isTabBarVisible (TransparentTitlebarTerminalWindow).
The pinned binary passes an address in x20 at 0x100006af4, 0x100096638
and 0x100096704, with options 5, 1 and 1. It uses Objective-C retain/release
around invalidate at 0x100095bbc. Keep Self indirect and the token an NSObject.

Darling Foundation 4bca94dd builds NSKeyValueObserving.m. Each token owns
one ARC registration with a weak subject and a copied block. Stop clears
the callback once and unregisters that observer. A callback already copied
can finish. No user handler runs under the registration lock. The retained
C handle is borrowed by invalidate and consumed only by token deinit.

Only KVC-compatible paths and new/initial are supported. On delivery the
getter reads the current typed value. This assumes synchronous, serialized
property changes as in these UI callers. It does not preserve earlier
snapshots across nested changes, implement collection deltas, old or prior,
or add missing AppKit setters. Invalidate before subject teardown on runtimes
requiring explicit removal.

## Checks

Run from this directory with Swift 6.4.2, LLVM, GNUstep Base 1.29 and
libobjc2 (ARC and blocks). Set GNUSTEP_OBJC_FLAGS and GNUSTEP_BASE_LIBS
to override gnustep-config --objc-flags and --base-libs, including the
runtime include, library and rpath directories for split installations.

    python3 -B check.py --thin "$THIN"

A real GNUstep subject drives a Swift client. Linux Swift lacks Objective-C
interop, so the client supplies a host superclass, a typed getter over the
fixture and an explicit key. A missing-removeObserver mutant must exit 79.
The separate ARM64 compile tests the Darwin entry point and consumer,
checks indirect Self and result conventions, and compares definitions to
the pinned matrix. Diagnostic headers are for object checks only.

## SDK replay

Set K to this absolute directory and WORK to scratch space. Use the same
Objective-C header search paths as the existing Darling build.

    clang -target arm64-apple-macosx27.0 -isysroot "$RUNTIME/sysroot" \
      -O2 -fblocks -fobjc-arc -c "$K/Registration.m" -o "$WORK/Registration.o"

Append these flags to the parent build.py invocation, keeping the other overlays.

    --source "$K/KVO.swift" --include "$K/interop" --library "$WORK/Registration.o"

    python3 -B "$K/check.py" --thin "$THIN" --image "$OUT/Foundation"

With #867 present, KVO imports its existing NSObject declarations. The
combined diagnostic object covered all 25 KVO, notification and localization
imports. SDK linking still needs Swift core key path support including
_kvcKeyPathString and swift_getAtKeyPath, ObjC weak references, locks and
blocks. Host and object checks do not establish Darling guest delivery.
