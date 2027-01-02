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

## CPU variant without CGL pixel readback

Reuse the 79 objects above and the original verified Ghostty slice.
Run in a fresh output directory.

```sh
python3 -IB link/cpu_graphics.py "$scratch/src" "$scratch/graphics" \
  "$scratch/work/AppKit.flat" "$thin" "$scratch/cpu" \
  "$CAIRO_INCLUDE" "$FONTCONFIG_INCLUDE" "$FREETYPE_INCLUDE"
```

The probe first reproduces the original image. In a scratch copy of the
pinned CGDirectDisplay.m it makes the optional Linux write tracker
unavailable. The source's existing zero-count path compares framebuffer
contents each time. This may cost more CPU. Keeping CGLPixelSurface in
this control must restore all 1,567 exports and all imports except
`__elfcalls`.

The final host diagnostic omits CGLPixelSurface.m.o. It loses 12 class,
metaclass and ivar symbols and drops seven GL calls and the O2Surface
class import. It retains 325 AppKit matches and 48 of 53 required
Ghostty names, with 696 flat imports before supplying dependencies.
CoreGraphics.inputs records the 78 objects in order for a separate
strict link. This variant cannot provide OpenGL pixel readback. It
does not change QuartzCore or test framebuffer presentation in a guest.

## Fixed C05 display connection

Append `--c05` to the cpu_graphics.py command above. In a scratch copy
of the pinned CGS.m this replaces backend bundle discovery with a built-in
CGSConnection subclass. It keeps the original connection registry, denial
check and screen cache. The single mode matches runtime/start/harness/display.rs
and TirolDisplay (400 by 300 points, 800 by 600 pixels). AppKit still owns
the window and the XRGB submission. There is no native server handle, CGS
window creation, input device or mode switching in this profile.

Use `$scratch/cpu/c05/CoreGraphics.inputs` for the separate strict link.
The host check requires the same exports and imports as the CPU control.
Calling check_connection on that control fails the screen builder check.
Only stage a signed, strictly linked image. Link `$scratch/cpu/cgs_probe.o`
against that CoreGraphics, libobjc and libSystem. Run with signature
verification on both slides. Exit 37 checks the cached main connection,
one active display, logical bounds and current mode through CoreGraphics.
Codes 41 through 45 distinguish connection, display enumeration, bounds,
missing mode and incorrect mode dimensions. Check AppKit drawing separately.
