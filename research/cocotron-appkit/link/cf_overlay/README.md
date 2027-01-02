# Swift CoreFoundation overlay

From research/cocotron-appkit use the [stock drawing inputs](../ui_draw/README.md)
and a fresh output directory. CG is the signed seven-import overlay build
from #743, CG_SOURCE its link/cgfloat_runtime source directory at 086c9675.
Use the unchanged arm64 Ghostty slice for THIN.

```sh
python3 -IB link/cf_overlay/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$LAYOUT" "$TSTART" "$KERNEL" "$OUT" "$THIN" "$CG" "$CG_SOURCE"
```

The pinned executable has nine strong chained imports at ordinal 26.
Five use the local _CFObject protocol and defaults. The other four use
CGFloat metadata and Codable conformances through LC_REEXPORT_DYLIB.
There is only one CGFloat definition. The weak FORCE_LOAD entry appears
in the symbol tables of Ghostty and DockTilePlugin, once per image.
Neither is counted as an executable chained import.

Import the C declarations as the underlying CoreFoundation module.
With a separate CFBridge module the compiler emitted an empty CFData
Equatable witness and the guest faulted at zero. The checker requires
the witness in SIL, all nine bindings via the overlay in a separate
consumer, and exact omission sets with neither library and with only
CoreGraphics. Two signed boots compare separate equal and unequal
CFData objects, CFHash, Swift hashing and a CGFloat Codable existential.
Both passed at 7,306 pages with exit 37. Only CF-backed objects are
valid conformers. The surface is limited to the measured overlay.

## Host-only closure

```sh
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART"
```

ROOT mirrors absolute image paths or names a JSON dictionary mapping
each path to its local file. closure.json rows give guest path, SHA-256,
s1 slide and s2 slide. Inputs extend the #705 Metal set with #748 host
SwiftUI, #743 CoreGraphics, #749 UserNotifications and this provider.
The earlier typed label library is excluded. The script checks every
hash and disjoint 16 KiB-rounded Mach-O spans including dyld, skipping
unmapped page zero. It runs both planners for each row below on both
layouts and rejects an unexpected launch directory.

| Images | Input bytes | First missing library |
| --- | ---: | --- |
| 120 | 117100800 | UserNotifications |
| 121 | 117199744 | libswiftCoreFoundation.dylib |
| 122 | 117234144 | libswiftDarwin.dylib |

The measured tplan and tstart SHA-256 values were
`bc475f3767e8f037f17747f3ea3e223d23f10e14668906e83eaa14f3f1722e32`
and `465dffdc076c3e402b94b0e90a62681f8520d31c2c15b0219c7c829ac8183d22`.
Signature verification was enabled for tstart. The missing dependency
prevents a complete launch. No diagnostic graph image entered a guest.

## Darwin signal disposition

Use the same inputs with a fresh DARWIN directory. The standalone
client compares pointer bits twice with the SDK's C SIG_IGN, SIG_DFL
and SIG_ERR. It never invokes the disposition or installs a handler.

```sh
python3 -IB link/cf_overlay/darwin.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$LAYOUT" "$TSTART" "$KERNEL" "$DARWIN" "$THIN"
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART" \
  "$DARWIN/libswiftDarwin.dylib"
```

Ordinal 29 has one strong chained getter. The weak swift_Builtin_float
force-load entry from llvm-nm has no chained site. The getter reads
the pinned C macro through an inline function. The provider has one
export and no dependencies. The independent client binds only that
getter, and omission fails on it alone. Both signed boots passed at
5,266 pages and exit 37. This covers the sentinel only.

The optional fourth plan input adds a fourth case after the previous
three. Both layouts have disjoint spans for 123 images at 117,267,552
bytes. Both tools next reported /usr/lib/swift/libswiftDispatch.dylib,
with 34 strong ordinal 30 chained imports in the executable.

## Swift Objective-C overlay

Use the same stock drawing inputs and a fresh OBJECTIVE directory. DISPATCH
is the [standalone Dispatch output](../dispatch_overlay/README.md).

```sh
python3 -IB link/cf_overlay/objc.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$LAYOUT" "$TSTART" "$KERNEL" "$OBJECTIVE" "$THIN"
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART" \
  "$DARWIN/libswiftDarwin.dylib" "$DISPATCH/libswiftDispatch.dylib" \
  "$OBJECTIVE/libswiftObjectiveC.dylib"
```

The executable has seven strong chained imports at ordinal 36. The weak
swiftObjectiveC force-load symbol has no chained site. The separate client
binds exactly those seven names from the overlay. Omitting it leaves all
seven unresolved. The provider uses the signed libobjc for selector
registration and Objective-C message sends.

Both signed standalone layouts passed at 5,270 pages with exit 37. The
Swift client compares a one-pointer Selector against the Objective-C
compiler's @selector(isEqual:) and checks a different spelling. Three
instances of a native NSObject subclass exercise value equality across
distinct objects, inequality, generic Equatable and Hashable witnesses,
and seeded hashing with 42 and -1. These checks cover the measured subset
and do not establish general Objective-C overlay compatibility.

The host-only plan has 125 disjoint images and 117,438,160 bytes. Both
tools on both layouts next reported /usr/lib/swift/libswiftSystem.dylib
(three strong FilePath names at ordinal 39). The intervening QuartzCore
and Spatial overlays are weak loads with no chained sites.

## Swift System paths

Use the same stock inputs with a fresh PATHS directory. SWIFT_SYSTEM is a
local Git repository containing apple/swift-system at the Darling
submodule pin c8a44d836fe7913603e246acab7c528c2e780168. The script reads
the pinned Git objects and does not modify the checkout.

```sh
python3 -IB link/cf_overlay/system.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$LAYOUT" "$TSTART" "$KERNEL" "$PATHS" "$THIN" "$SWIFT_SYSTEM"
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART" \
  "$DARWIN/libswiftDarwin.dylib" "$DISPATCH/libswiftDispatch.dylib" \
  "$OBJECTIVE/libswiftObjectiveC.dylib" "$PATHS/libswiftSystem.dylib"
```

The seven upstream FilePath units use their real SystemString storage,
separator normalization and platform string conversions. Two internal
support files are sliced in scratch to exclude unrelated errno, raw
buffer and TLS helpers. The Darwin Clang module supplies SDK sys/types.h
and string.h. The build leaves ENABLE_MOCKING off. File operations and
temporary directory management are outside this subset.

Ghostty calls the String initializer at 0x100013f1c with the destination
in x8 and uses it in x20 at the string getter at 0x100013f24. The separate
client uses the same indirect convention. Its only three ordinal-one
imports match Ghostty ordinal 39 exactly, including the metadata accessor.
Omitting the provider fails on exactly those three names.

Both signed layouts passed at 5,292 pages with exit 37. UTF-8 comparisons
cover empty and root paths, duplicate and trailing separators, retained
dot components and backslashes, Unicode including decomposed spelling,
and termination at an embedded NUL. No file access is requested.
The Objective-C replay still produces the same signed overlay digest.
Both host planners on both layouts reached
/usr/lib/swift/libswift_StringProcessing.dylib with 126 disjoint images
totaling 117,693,040 bytes. Only the separate client boots.
