# CoreDrag image state for a serial event owner

This original Apache-2.0 research provider implements two WebCore imports.
It stores the current gesture's image. It does not start an AppKit drag,
render pixels, deliver events or perform a drop.

## Evidence

- [WebCore PAL HIServicesSPI.h](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebCore/PAL/pal/spi/mac/HIServicesSPI.h#L95-L133)
  declares an opaque pointer, a version-one descriptor and C linkage.
  On arm64 the descriptor is 72 bytes with five pointers at offset 32.
  The setter takes a two-double point by value, a descriptor pointer, an
  opaque region and a float. It returns a signed 32-bit status.
- [PasteboardMac.mm](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebCore/platform/mac/PasteboardMac.mm#L753-L822)
  checks the pasteboard change count, prepares bitmap planes, flips rows
  if needed, rounds the offset and passes alpha 1. It releases the region
  immediately and asserts success. The descriptor is local. Copying the
  visible rows and rectangle avoids retaining any borrowed pointer.
- Darling [HIServices.c](https://github.com/darlinghq/darling/blob/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/ApplicationServices/HIServices/src/HIServices.c)
  has untyped stubs at lines 788 and 1130. We use PAL for the ABI.
  [MacErrors.h](https://github.com/darlinghq/darling/blob/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/CoreServices/include/CarbonCore/MacErrors.h#L732-L743)
  supplies error values. Mapping bad handles to -1850, bad regions to
  -1860, bad images to -1861 and invalid offset or alpha to -50 is local
  policy. Exact system error precedence is unknown.
- [Cocotron CoreGraphicsPrivate.h](https://github.com/darlinghq/darling-cocotron/blob/28b9a60d5d16a137d6b40a1af7a3089982e2924c/CoreGraphics/include/CoreGraphics/CoreGraphicsPrivate.h#L56-L57)
  declares the rectangle helpers. They are specific to this SDK.

## Ownership and limits

The event owner links provider.o into its own image. On one serialized,
non-reentrant event loop it calls the hidden tirol_drag_begin with fresh
session storage, consumes the snapshot while length is nonzero and calls
tirol_drag_end before freeing storage. A borrowed handle expires at end.
Do not recycle addresses while stale handles may exist. Ending invalidates
the snapshot by clearing length. It does not erase backing bytes.

Only a live current session accepts updates. The caller must supply a valid
CGS object and readable, non-overlapping source storage. The accepted shape
is a finite positive rectangle at the origin in points. Pixels can have
different dimensions. The provider accepts packed 8-bit, four-sample,
32-bit pixels with alpha, up to 64 KiB including row padding. It preserves
byte order and stores offset and opacity separately. No conversion or
compositing occurs. Rejected updates leave the previous snapshot intact.

## Strict SDK replay

From this directory with unwrapped LLVM 21.1.8, use a fresh output path.

```sh
CG="$SDK/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
sh build.sh "$CG" "$OUT"
```

Keep the original WebCore objects and providers including CoreGraphics
fixed. Add only `$OUT/provider.o` to a second strict link. Compare sorted
undefined names. Expect only `_CoreDragGetCurrentDrag` and
`_CoreDragSetImage` to disappear if both were present. Full WebCore replay
is separate. The script checks omission with a C++ caller and links it
both directly and via a two-export dylib. The standalone dylib is for link
comparison only. Without a same-image event owner there is no current drag
and writes fail, which can trigger WebCore's debug assertion.

Tested SHA-256 values follow.

```text
48ddc4b443623091e2ddd6abe971d70d11b0d831f688ba1542f9b4948e94c033  CoreGraphics
6756d9bf250b817fcc34a0a79d2702b05654b62b9201137b054c211f8c77aab3  provider.o
a9aee253565a02e269e5b923395e6a6af2a301d4758fded1d3d6854abeafce4c  libTirolCoreDrag.dylib
```

## Signed C05 checks

With the repository Rust toolchain, Python and qemu-system-aarch64, run
`python3 -IB check.py "$CG" "$FRESH_OUT"`. This includes the strict links.
Only the guest test substitutes a rectangle fixture for CGS. The same
provider object runs with a C++ caller and a C event owner. Both signed
layouts printed one drag marker and exited 37. Controls include nested
begins, foreign and expired handles, mutated inputs, padded rows, image
replacement, invalid layouts, oversized stride, invalid shapes and
non-finite arguments. The actual SDK region helpers were linked only.
