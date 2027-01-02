# Stroke, trim, clip and host material replay

This isolated extension keeps #733 unchanged. It applies three zero-fuzz
patches to hash-checked scratch sources. The ARM64 image adds the ten
remaining strong names for this group at Ghostty ordinal 22. Coverage is
448/654 strong plus four weak names. 206 strong names remain. The checker
requires 292 positive nonweak imports, 394 binds and 2,280 rebases, checks
the independent client's ten undefined references and recompiles the
previous client to check all 31 earlier references.

Use the ui_shapes setup including UI_PAINT at #727, FREETYPE_INCLUDE,
FREETYPE_LIB, GNU patch, LLVM 21.1.8 and Swift 6.4.2. Supply the successful
#733 output directory including its SwiftUI.swiftmodule for comparison.

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_stroke/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$SHAPES_OUTPUT" \
  "$scratch/out"
```

## Pinned caller evidence

- 0x10008f8b0 preserves the hierarchy getter result in x25. The store at
  0x10008f944 uses w25. Secondary at 0x10004cac8 and tertiary at 0x1000fd990
  also use 32-bit stores. The adjacent 64-bit field at 0x10008f94c is aligned
  at +40 after the +32 store. This establishes field width only. No array
  stride was observed there. Compiling Stride.swift against both modules
  checks that local ARM64 size and stride change from 8/8 to 4/4.
- RoundedRectangle reads its second field offset through metadata +0x14 at
  0x1000470c8 and stores two doubles at the base at 0x100047108. Uneven
  reads +0x14 at 0x10016a2dc and writes four doubles at 0x10016a30c/310.
  Capsule initializes RoundedCornerStyle.continuous at the base via the
  witness call at 0x1000d6acc. Generated style getters read +16, +32 and
  +0 respectively. RoundedRectangle._Inset stores its amount through the
  second field offset at 0x10004c2fc/300.
- StrokeStyle takes d0, w0, w1, d1, x2 and d2. The caller at 0x1000471c0
  supplies x8 and copies 40 bytes at 0x1000471e4–1f0. The stroke metadata
  field at +0x24 is read at 0x10004c318. An extra generic path constraint
  on the type produced +0x2c in the first build. Conditional conformances
  keep that constraint off stored metadata. The checker rejects drift.
- The shape view loads style and fill offsets at +0x34 and +0x38 and stores
  0x0100 as a halfword at 0x10004c348–358. The replay checks both metadata
  offsets and the two default fill bytes. Both Material getters write via
  x8, as used at 0x1000fdde8 and 0x100048030. Private material storage and
  complete protocol layouts remain unverified.

## Scope

The Linux client checks length-based trim, implicitly closed fills, centered
strokes, caps, joins, miter limits, dash phase and invalid ranges. Contours
use eight segments per quarter turn. Continuous corners use a fourth-power
curve approximation. The circular radius initializer sets both axes equally.
Only simple single contours are exercised. Dash lengths must be positive
and processing stops with empty coverage beyond 4,096 intervals.

The shared host raster tests subpixel clipping, hard edges, offset order and
content regions independent of paint. Hit testing is per placement. The
local material policy uses a caller-supplied backdrop in shape coordinates,
a 5×5 or 3×3 premultiplied box filter and a scheme tint. Missing backdrop
samples fail rendering. There is no live window capture, native vibrancy,
event routing, diagnostic guest staging or application compatibility claim.

Original Apache-2.0 work from public API shapes, measured caller observations
and local compiler output. The ARM64 build uses the installed CGLineCap and
CGLineJoin. Linux uses local cap and join choices for the software raster.
