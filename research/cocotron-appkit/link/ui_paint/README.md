# Text and Color to AppKit

Host-only SwiftUI drawing experiment on #726. This rebuilds the layout
module, consumes it from LeafPaint, and compiles a separate ARM64 consumer
that initializes a PaintHost and changes its root. No diagnostic image is
installed or passed to a guest.

## Run

Use #726's Swift 6.4.2 and LLVM 21.1.8 setup with FreeType 2.15.0 headers
(the directory containing ft2build.h), a matching Linux library directory
and local DejaVuSans regular, bold, mono and mono bold TrueType files.
From research/cocotron-appkit run

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_paint/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$REPRESENTABLE_OUTPUT" "$COLOR_DIR" "$HOST_DIR" \
  "$FT_INCLUDE" "$FT_LIB" "$DEJAVU_DIR" "$scratch/out"
```

The first 14 arguments are unchanged from link/ui_modifier/check.py.
Outputs include first.png and second.png, the original top-down RGBA files,
omission logs, and two separate linker-signed ARM64 images. Keep these
diagnostic outputs in scratch. The pixel tests run on Linux only.

## What the checks establish

- The shared Swift code traverses actual Text and Color values. Layout
  gets advances and a common baseline from FreeType. Rasterization uses
  the same glyph selection, grayscale masks, kerning and premultiplied
  source-over on both targets. The host consumes #726's Linux module.
  It checks every pixel in a clipped translucent overlay, two distinct
  ink colors, font weight and mono changes, light/dark masks, missing font,
  unsupported line break and bounds. A second scene changes the accent
  and title, then a third draw reproduces the original bytes.
- The reference Linux run measured 113 regular and 161 bold pixels for
  A at 22 pixels, including 130 partially covered pixels across the pair.
  The two 416 by 184 scenes differed at 3,264 pixels. The PNGs are encoded
  directly from opaque raster rows without substituting a host UI.
- On ARM64, PaintHost subclasses NSHostingView and overrides drawRect:.
  The bridge copies pixels into a CGImage and submits it to the current
  AppKit context. The strict link checks the draw thunk, client constructor
  and root setter, all #726 exports, 318 strong imports, 391 bind sites
  and 1,416 rebases. Removing FreeType or CoreGraphics independently must
  break the link. There are no new measured Ghostty exports.
- The AppKit view is a link experiment. The partial framework keeps the
  #726 export list and links the consumer objects directly. AppKit
  callback delivery, image orientation and output remain untested here.
  The SDK contains no fonts. A caller must supply accessible font paths.
  On the f06737df guest, a separate signed probe found that FreeType's
  fopen path failed with EMFILE even when POSIX open could read those
  files. Host raster success does not establish guest stdio support.

Scope is one point per pixel, up to 4096 by 4096, single-line scalar
mapping with pair kerning inside runs. No complex shaping, wrapping,
fallback font search or native-view compositing. Regular and bold files
approximate weights. Monospaced digits select the mono face for a run.
Explicit CTFont identity is not carried through the local font resolver.
Unsupported leaves abort the frame. A failed draw leaves submitted false.
The host is opt-in and existing #726 behavior is untouched.

Original Apache-2.0 code using the public FreeType API and source-built
AppKit and CoreGraphics. No fonts, external source or binaries included.
