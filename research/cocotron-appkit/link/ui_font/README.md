# Font values and environment snapshots

This host experiment covers the 24 Font and three EnvironmentValues.font
strong imports at SwiftUI ordinal 22 of the pinned Ghostty ARM64 main.
It uses immutable font descriptors. Semantic sizes scale with a supplied
factor, fixed sizes and CTFont point sizes stay absolute. Weight and design
modifiers preserve the source. The desktop size table is a local policy,
not a measurement of Apple rendering. CoreText faces retain identity and
map bold and monospace traits. Other face traits remain on the stored face.

## Run

Use Linux Swift 6.4.2 and LLVM 21.1.8 on PATH. Supply the L15 cache and
isolated #684 runtime, signed SDK root, cocotron-appkit source checkout
(with Darling SDK headers), pinned Ghostty 1.4.0 ARM64 main and a fresh
scratch directory. From this directory, with #707 and #709 fetched:

```sh
scratch=$(mktemp -d)
git show 1aed0017:research/cocotron-appkit/link/ui_values/Values.swift > "$scratch/Values.swift"
git show 1b5873d3:research/cocotron-appkit/link/ui_environment/Environment.swift > "$scratch/Environment.swift"
python3 -IB check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$scratch/Values.swift" "$scratch/Environment.swift" "$scratch/out"
```

The Linux client links separately against the numeric CoreGraphics subset
and SwiftUI. It checks scaled and absolute sizes, style identity, modifier
precedence and independent environment snapshots. Linux lacks CoreText,
so the CTFont initializer is checked only in the ARM64 link.

The two ARM64 images use chained fixups, linker signatures and strict
two-level binding. The SwiftUI export list restricts visibility to the
27 measured names. The observed image SHA-256 was
`61eec0d793ab61273ea1cd3cb3c4cd47d74b5f7d5b57bad72ebce989eae5eafd`.
There are 118 strong imports, 123 bind sites and 317 rebases. Omitting
the Swift CoreGraphics overlay loses CGFloat metadata. Omitting signed
CoreText loses CTFontGetSize and CTFontGetSymbolicTraits. The checker
requires those exact failures. See inputs.json, trace.json and the
per-image binding lists in the output directory.

In a separate scratch link, adding the #708 base objects and #710
Animation.o to Fonts.o with the union export list covered 180 of 654
strong names. Values and Environment are already in Fonts.o. The two
Text modifiers and two Foundation attributed-string names containing
Font remain uncovered. No app execution, rendering or guest staging.
Neither partial image is a replacement for its full framework.

## Provenance

Original Apache-2.0 experiment using public API shapes and measured
import names. The build reads the pinned Darling swift-corelibs-foundation
bec43f65 CGFloat.swift through Strideable (lines 1–642, Apache-2.0 with
Swift Runtime Library Exception), excluding unrelated math functions and
later conformances. FontCT imports the Cocotron CTFont.h from the Darling
2e20fd3d SDK directly. Explicit module maps avoid pulling in the entire
Darwin umbrella. No external source, SDK or binary is vendored.
