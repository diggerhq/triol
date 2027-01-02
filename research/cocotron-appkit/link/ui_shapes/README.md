# Shape fills and style resolution

Host-only extension of the geometry replay. The 31 names in imports.txt
add 31 strong matches at ordinal 22 in the pinned ARM64 main. The partial
SwiftUI image reaches 438/654 strong plus four weak exports, leaving 216
strong names unresolved. The strict installed link checks ten loads, 291
positive nonweak imports, 389 binds and 2,118 rebases.

## Replay

Use the Swift 6.4.2, LLVM 21.1.8 and GNU patch setup from ui_geometry.
From research/cocotron-appkit, point UI_PAINT to the shared raster sources
from #727. The checker pins the four files and compiles them on Linux.
FREETYPE_INCLUDE contains ft2build.h and FREETYPE_LIB contains libfreetype.so
(tested with FreeType 2.15.0).

```sh
scratch=$(mktemp -d)
git archive 80898dc0bf9e14f66b76132baad1feed460816d4:research/cocotron-appkit/link/ui_paint |
  tar -x -C "$scratch"
export UI_PAINT="$scratch" FREETYPE_INCLUDE FREETYPE_LIB
python3 -IB link/ui_shapes/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$GEOMETRY_OUTPUT" \
  "$scratch/out"
```

The checker extends the pinned layout in scratch with a shape leaf. It
compares all 31 names with both the restricted exports and an independent
ARM64 client's undefined references. The client links with the full object
for access to SPI. Ghostty saves the AnyShapeStyle return in x20 from x0
after 0x1000e4d90, consumes a hierarchy level in x0 at 0x10008f8b0 and
copies d0 through d3 after 0x10016a2a4. The checker inspects the generated
return sequences. Protocol internals and full shape ABI remain unverified.

## Behavior and limits

The local policy resolves scoped styles against the parent environment.
Hierarchy levels multiply opacity by 1, 0.6 and 0.3. The default background
is white in light mode and black in dark mode. Relative styles apply to
shape fills. Corner radii clamp to half the smaller side. Circle uses the
shorter dimension and capsule spans the full box.

Raster.swift samples actual layout placements on a 12 by 8 host canvas
with a four by four subpixel grid. It averages premultiplied components
and passes straight RGBA to leaf_fill. Controls check edge coverage,
source-over order, offsets, semantic colors, gradient direction, inset
bounds and rejection of an empty gradient. The Linux client also tests
uneven corners and nested style scope. Earlier layout, gesture, button
and preference controls rerun.

This covers filled shapes only. Stroke, trim, clipping, content hit shapes
and materials remain open. No guest staging, platform drawing or application
execution is claimed. Original Apache-2.0 code based on public shapes,
measured imports and local compiler output.
