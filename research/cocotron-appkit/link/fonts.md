# CoreText demand from Ghostty and AppKit

Run the [AppKit diagnostic](README.md) first. Use the same pinned sources,
LLVM 21.1.8, Fontconfig and FreeType include paths. Set HARFBUZZ_INCLUDE to
the directory containing hb.h and hb-ot.h (tested with HarfBuzz 14.5.1).
These three header sets are compile inputs only.

```sh
python3 -IB link/fonts.py "$scratch/src" "$scratch/fonts" \
  "$scratch/work/AppKit.flat" "$FONTCONFIG_INCLUDE" "$FREETYPE_INCLUDE" \
  "$HARFBUZZ_INCLUDE" --jobs 8
```

Use a fresh output directory. Add `--thin /path/to/ghostty-arm64` for an
already extracted pinned slice. The checker verifies its digest and the
CoreText load at ordinal 15. It compares the required imports with direct
exports and saves Ghostty.matched and AppKit.matched.

| Input | Ghostty required matches | AppKit.flat matches |
|---|---:|---:|
| constants.c alone | 5 of 60 | 5 |
| 25 Cocotron units | 60 of 60 | 57 |

The pinned upstream CMake source list has 28 units. We exclude
CTNotImplemented.c, CTUnimplemented.c and CTFontSPIFailLoud.c. Two source
roots produced identical diagnostic images with 556 exports and SHA-256
`25c8c58269c3e6787346f51cf585f8699db7b3c6a1bfaff321c0b2337b7934ba`.

The strict link without providers fails. See strict.errors. The second
link uses dynamic lookup to inventory 333 unresolved imports in CoreText.flat,
including 48 HarfBuzz and nine FreeType names. Keep this diagnostic image out
of the guest store. The separate strict constants build remains unchanged.
These measurements establish symbol coverage only. Font selection, shaping
and drawing still require execution tests.
