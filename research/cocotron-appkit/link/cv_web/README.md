# Signed CoreVideo display link

Use LLVM 21.1.8, the [stock signed replay inputs](../ui_draw/README.md),
the strict L04 library SDK, and the configured
[Darling 2e20fd3d source tree](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/CoreVideo).
Keep generated objects and binaries local. With a fresh OUT path and a
C05 worker kernel, from research/cocotron-appkit run

```sh
python3 -IB link/cv_web/check.py "$RUNTIME" "$LAYOUT" "$SDK" "$DARLING" \
  "$TSTART" "$KERNEL" "$OUT"
```

The WebCore/vImage experiment built a separate pixel provider
(21ae9b4f) from constants.c, CVPixelBuffer.c, CVPixelFormatDescription.c
and CVHostTime.c. The baseline stage in check.py reproduces it with
Clang targeting ARM64 macOS 14 at -O2 and ld64.lld targeting 14/27,
dead stripping to base.txt against libSystem, CoreFoundation, CoreGraphics
and IOSurface. Its 36 exports are the comparison set for this link.

The [installed CoreVideo](../cf_overlay/closure.json) (02163c27) is a
different build. This experiment checks preservation of its seven
[display API names](../corevideo.py) only. It neither reproduces nor
replaces that installed image.

Add the real CVDisplayLink.mm implementation and
retain the union of the [existing seven calls](../corevideo.py) and
the six in extra.txt. Four overlap. The resulting 45-export provider
retains the baseline import set. The independent client must miss exactly
six symbols against the pixel-only baseline.

The [guest display](../tirol_cgs.m) reports display 1 with a valid mode
and zero refresh rate. The provider falls back to 1000/60000 seconds.
It uses a detached pthread and the Mach clock. The main thread makes
system calls so the cooperative worker can run. The third callback stops
the link. The client checks timestamps, worker identity, callback context,
a 50 ms interval without further deliveries, a second stop and release.
This tests software timing only. It does not measure panel refresh,
synchronization with framebuffer scanout or an active WebCore renderer.

On the #777 combined tree a9ad6365 both layouts passed at 5,267 pages
and exit 37. The nominal period was 16,666,666 ns in the timestamps.
First to third callback spans were 33,323,835 and 33,333,539 ns in one
run. Scheduling affects measured intervals.

## Strict host comparison

Use the #781 expanded WebCore clang++ link arguments with its expanded
CoreUI and preceding providers. Remove the direct CoreVideo input and
leave undefined policy to the script. From the build directory run

```sh
python3 -I "$ROOT/research/cocotron-appkit/link/cv_web/delta.py" "$OUT" "${LINK[@]}"
```

Both host links must fail on unresolved names. The checker substitutes
the two providers and requires only the six measured names to disappear.
Measured 54 to 48. WebCore stays outside the guest.
