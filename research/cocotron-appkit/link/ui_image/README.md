# Image, Label and ImageRenderer

The strict ARM64 replay adds the 14 strong names in imports.txt at ordinal
22, reaching 462/654 strong plus four weak exports. 192 strong names remain.
The signed partial image has 301 positive nonweak imports, 414 bind sites
and 2,395 rebases. The independent client requires all 14 references and
links with the full object for SPI access. Omitting AppKit must lose NSImage,
NSBitmapImageRep and NSDeviceRGBColorSpace. Their framework ordinal is 5.
NSBundle binds to Foundation at ordinal 6.

## Replay

Use the #734 inputs and successful output directory, including the ui_shapes
environment variables UI_PAINT, FREETYPE_INCLUDE and FREETYPE_LIB. Use the
stock ui_draw kernel and tstart and its #681 layout JSON. The signed guest
probe uses only the Objective-C bridge, stock providers and system dyld.
It never loads a diagnostic SwiftUI image. Run from research/cocotron-appkit.

```sh
scratch=$(mktemp -d)
headers="$SRC/darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
python3 -IB link/ui_image/probe_image.py "$LAYOUT" "$RUNTIME" "$headers" "$SDK" \
  "$k/stock/runtime/start/target/debug/tstart" "$k/stock-kernel/kernel.elf" "$scratch/probe"
export IMAGE_CAPTURE="$scratch/probe/plus.rgba"
python3 -IB link/ui_image/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$STROKE_OUTPUT" \
  "$scratch/out"
```

The probe passes a four-pixel RGBA buffer through a real NSBitmapImageRep,
NSImage and readback. It checks all channels including partial alpha, rejects
wrong dimensions and missing named and system images, then requests plus
through the provider's system symbol API. It verifies visible and clear
pixels, and compares every captured byte across two signature-verified
layouts. Both exited 0 with 421 EL0 traps. The capture contains two one-byte
dimensions followed by straight RGBA8. Its SHA-256 is
81dc267ae9f46c2a4d8535ab233ad33beab6bb51e27f7adfbb49072a9aad9cf9.

The Linux client reads that 16×16 capture, checks native size and every
pixel at 2×, and lays it out with an Add title rendered by the #727 FreeType
raster and local DejaVu Sans. The measured label is 45×17 with a four-point
gap. A separate grid checks stretch, tile, corner preservation, compressed
caps, unsupported insets and straight-alpha compositing. The earlier host
pixel, gesture, preference, button and layout tests also run.

## Limits

Ghostty stores the result of Image(nsImage:) in one word at 0x100022578
and passes that storage to ImageRenderer at 0x1000225a4. The frozen Image
owns a single box. The host checks Image and Optional<Image> sizes. The
renderer uses nearest-neighbor sampling and a one-pixel-per-point canvas
bounded to 4096 on each axis. Caps must leave a positive source center.
Explicit bundles use exact resource paths. Linux has no AppKit name lookup.

The signed probe executes the bridge only. Swift image rendering runs on
the host. The label pixel control supplies an explicit single-run text
rasterizer. Without a text provider, including the current nsImage getter,
text-containing trees fail closed. Platform views and full private layout
compatibility remain unverified. No artwork or font files are committed.
Original Apache-2.0 code from public API shapes and measured local behavior.
