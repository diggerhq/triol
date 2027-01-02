# Image, Label and ImageRenderer

The strict ARM64 replay adds the 14 strong names in imports.txt at ordinal
22, reaching 462/654 strong plus four weak exports. 192 strong names remain.
The signed partial image has 314 positive nonweak imports, 427 bind sites
and 2,427 rebases. The independent client requires all 14 references and
links with the full object for SPI access. Omitting AppKit must lose NSImage,
NSBitmapImageRep and NSDeviceRGBColorSpace. Their framework ordinal is 5.
NSBundle binds to Foundation at ordinal 6. Nine FT functions bind directly
to libfreetype at ordinal 11. The checker independently omits FreeType and
requires all nine undefined symbols. Text adds no further Ghostty imports.

## Replay

Use the #734 inputs and successful output directory, including the ui_shapes
environment variables UI_PAINT, FREETYPE_INCLUDE and FREETYPE_LIB. Use the
stock ui_draw tstart and its #681 layout JSON. The #728 kernel gets two
hash-checked DejaVu Sans files in the scratch tree to seed F01. The signed
probe uses the shared Swift GlyphLine, #727 C raster, Objective-C bridge,
stock providers and system dyld.
It never loads a diagnostic SwiftUI image. Run from research/cocotron-appkit.

```sh
git fetch origin refs/pull/728/head
scratch=$(mktemp -d)
bash link/ui_image/font_kernel.sh "$scratch/kernel"
headers="$SRC/darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
python3 -IB link/ui_image/probe_image.py "$LAYOUT" "$RUNTIME" "$headers" "$SDK" \
  "$k/stock/runtime/start/target/debug/tstart" \
  "$scratch/kernel/seeded/kernel.elf" "$CACHE" "$scratch/probe"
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
layouts. A second control converts a premultiplied bitmap through CGImage
and initWithCGImage, requiring 68/34/17/85 to read as 204/102/51/85.
The probe checks different regular and bold output and rejects an absent
font. It composes the symbol with a 13 px Add title and checks every byte
through NSImage again. Both exited 0 with 768 EL0 traps.
Each capture contains two one-byte
dimensions followed by straight RGBA8. The plus SHA-256 is
81dc267ae9f46c2a4d8535ab233ad33beab6bb51e27f7adfbb49072a9aad9cf9.

The Linux client reads that 16×16 capture, checks native size and every
pixel at 2×, and lays it out with an Add title rendered by the #727 FreeType
raster and local DejaVu Sans. The measured label is 45×17 with a four-point
gap. The default renderer must match the signed label byte for byte.
A red I and translucent bold blue Wide must yield identical pixels as
joined runs, adjacent independent leaves and separately rendered planes.
Missing regular or bold files invalidate the entire affected label.
A separate grid checks stretch, tile, corner preservation, compressed
caps, unsupported insets and straight-alpha compositing. The earlier host
pixel, gesture, preference, button and layout tests also run.

## Limits

Ghostty stores the result of Image(nsImage:) in one word at 0x100022578
and passes that storage to ImageRenderer at 0x1000225a4. The frozen Image
owns a single box. The host checks Image and Optional<Image> sizes. The
renderer uses nearest-neighbor sampling and a one-pixel-per-point canvas
bounded to 4096 on each axis. Caps must leave a positive source center.
Explicit bundles use exact resource paths. Linux has no AppKit name lookup.

The signed probe uses standalone Swift and Objective-C composition.
The SwiftUI layout and ImageRenderer tests run on Linux. The default
single-line raster uses the regular file for light through medium and the
bold file for semibold and bold, at rounded point sizes. It uses size and
weight only for CTFont input. Unsupported designs, tabular digits, missing
glyphs and zero-width lines fail. It does no wrapping or complex shaping.
The Darwin defaults require /sample/regular.ttf and /sample/bold.ttf.
Tests can override both paths with the fontFiles SPI. Platform views and
full private layout compatibility remain unverified. No artwork or font
files are committed.
Original Apache-2.0 code from public API shapes and measured local behavior.
