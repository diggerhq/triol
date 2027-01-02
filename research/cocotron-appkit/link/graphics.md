# CoreGraphics demand from AppKit and Ghostty

Run the [AppKit diagnostic](README.md) first. Reuse its pinned source tree,
LLVM 21.1.8, header paths and verified Ghostty cache. Set CAIRO_INCLUDE to
the directory containing cairo.h (Cairo 1.18.6). From research/cocotron-appkit
run the following command with a fresh output directory.

```sh
python3 -IB link/graphics.py "$scratch/src" "$scratch/graphics" \
  "$scratch/work/AppKit.flat" "$CAIRO_INCLUDE" "$FONTCONFIG_INCLUDE" \
  "$FREETYPE_INCLUDE" --jobs 8
```

Alternatively append `--thin /path/to/ghostty-arm64` for a verified slice.
The checker reads the pinned CoreGraphics CMake list, excludes
CGUnimplemented.c and CGPrivateFailLoud.c, and compiles 79 units. It
preserves the floating-point contraction setting for CGPathClipper.c.
Only headers are used from the host graphics libraries.

The strict link without dependencies must fail on undefined symbols.
The diagnostic link uses dynamic lookup. **Keep it out of the guest store.**
Its 1,567 direct exports match 325 of the 1,060 names in AppKit.flat.
AppKit.matched lists these names. Some may already have other providers.
CoreGraphics.flat lists 705 unresolved imports of its own, including 383
names containing O2. Check Onyx2D providers before attempting a strict link.

Of 53 required Ghostty CoreGraphics imports at ordinal 13, 48 match by name.
The remaining five are `_CGColorCreateGenericGrayGamma2_2`,
`_CGSCopySpacesForWindows`, `_CGSDefaultConnectionForThread`,
`_CGSGetActiveSpace` and `_CGSSpaceGetType`. The checker rejects a truncated
Ghostty slice, a changed AppKit list and removal of a matched required export.
This measurement establishes neither API behavior nor application startup.
