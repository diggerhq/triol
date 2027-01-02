# SwiftUI Color host experiment

The measured group has 31 strong names at Ghostty ordinal 22. It covers
RGB and grayscale, HSB, named colors, opacity, equality, foreground and
tint environment values and three NSColor initializers. No guest staging.

## Run

Use Linux Swift 6.4.2, LLVM 21.1.8 and a fresh scratch directory. Supply
the L15 cache, #684 concurrency output, signed SDK root, cocotron-appkit
sources with Darling SDK headers and the pinned Ghostty ARM64 main.
From research/cocotron-appkit, use the #708 base or extended output,
#710 check output and #711 check output. The latter contains the numeric
CGFloat module and signed overlay. The Swift files below come from
#707 1aed0017 and #709 1b5873d3. FONT is the absolute path to the
link/ui_font source directory from #711 3fe432a9.

```sh
scratch=$(mktemp -d)
git show 1aed0017:research/cocotron-appkit/link/ui_values/Values.swift > "$scratch/Values.swift"
git show 1b5873d3:research/cocotron-appkit/link/ui_environment/Environment.swift > "$scratch/Environment.swift"
python3 -IB link/ui_color/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$scratch/Values.swift" "$scratch/Environment.swift" "$FONT" \
  "$FONT_OUTPUT" "$BASE_OUTPUT" "$ANIMATION_OUTPUT" "$scratch/out"
```

The Linux Swift 6 client links to a separately compiled library. It checks
extended sRGB, linear conversion, all six hue sectors, negative hue wrap,
alpha composition, scheme resolution and independent environment snapshots.
Named colors and the two accent shades use a local palette. Hue wraps in
turns, saturation, brightness and opacity clamp to the unit interval.
Equality compares sources and opacity multipliers, preserving semantic
differences before resolution.

## ARM64 evidence

The target build imports Darling AppKit headers from 2e20fd3d. NSColor
inputs retain the original object. Component reads request device RGB
under the selected drawing appearance and return nil on conversion failure.
This is Cocotron's device conversion, without ICC matching. The reverse
initializer uses AppKit's dynamic provider and preserves platform colors.
The checker verifies method symbols in the signed AppKit image. These
callbacks did not execute on Linux or in a guest.

The combined SwiftUI image covers 211 of 654 strong names, up from 180
through #711. Two builds produced SHA-256
`9980ae293805da8a8047a59cc938162e16fe29ff85629e3781944733c6f81b26`.
The checker requires 150 strong imports, 182 bind sites, 523 rebases
and exactly five missing symbols when AppKit is omitted. Inspect
inputs.json, trace.json, exports, bindings.json and remaining in the
output directory. Compiler warnings about Darling NSWindowOrderingMode
and shim nullability are unrelated to the selected APIs.

The other six names containing Color require View, ShapeStyle,
Gradient.init(colors:), Text.foregroundColor or Foundation attributed
string support. No rendering or application compatibility claim.
Original Apache-2.0 code based on measured names, public API shapes,
the sRGB transfer function and HSV conversion. No SDK or binary included.
