# CPU QuartzCore host relink

Use the pinned sources, Metal headers, LLVM 21.1.8 and scratch directories
from [the combined build](appkit.md). From research/cocotron-appkit run

```sh
python3 -IB link/cpu_quartz.py "$scratch/src" "$scratch/metal" \
  "$scratch/combined" "$scratch/combined" "$thin" "$scratch/cpu"
```

For [#641](https://github.com/diggerhq/triol/pull/641), run its
link/tirol_display.py first and replace the **second** combined directory
with its display output. Add `--forward "$scratch/forward/AppKit"` to
also inspect the [forwarding variant](forwarding.md). Use a fresh output
directory for each run. QuartzCore.inputs and AppKit.inputs record the
link inputs for subsequent host probes. Never stage these dynamic-lookup
images in a guest.

Measured on #641 at 35a1ae0c with both combined build options. Each
AppKit image stayed byte-identical after replacing QuartzCore, including
all 5,444 direct exports, provider order and chained bindings.

| Build | QuartzCore SHA-256 prefix | Flat imports | Display AppKit prefix |
|---|---|---:|---|
| Standard | 5671522b | 127 | ec06f1b1 |
| With ImageIO | ad646af5 | 122 | aaf25a3a |

The 43-object control lacks CALayerContext and both CAOpenGLLayer symbols
and leaves both animation functions unresolved. The CPU build defines
both functions (RedrawsForAnimations is local), exports 630 names and
supplies all seven full AppKit bindings. The forwarding variant needs
five, omitting the GL class and metaclass, and loses 52 AppKit exports.
Ghostty binds seven of eight required names at ordinal 21. CAMetalLayer
remains absent. No GL, CGL, Metal or Vulkan entry points are imported.
Five IOSurface calls remain, including the pending-write query.
Strict links fail, starting with _objc_autorelease in QuartzCore.

The original CPU context renders synchronously into a private scale-one
bitmap up to 800 by 600. copyCPUImage returns a retained snapshot. There
is no native subwindow, autonomous timer, GPU drawing or presentation.
Rendering uses the model tree. Animation sampling on presentation layers,
pixels, dispatch and guest execution have not been tested.

The build selects clock traversal and interpolation from CARenderer.m
and the class and property methods from CAOpenGLLayer.m in the pinned
Darling Cocotron tree (28b9a60d, mixed MIT and GPL-3.0-or-later, see
individual notices). Hash checks guard the line ranges. Keep generated
includes and binaries outside Git. The CPU-specific methods are original.
