# Image, Label and ImageRenderer

The strict ARM64 replay adds the 14 strong names in imports.txt at ordinal
22, reaching 462/654 strong plus four weak exports. 192 strong names remain.
The signed partial image has 330 positive nonweak imports, 443 bind sites
and 2,440 rebases. The independent client requires all 14 references and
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

## NSHostingView and signed presentation

The pinned #722 root setter updates storage and sets needsDisplay. The
replay inserts draw.swift.inc into that verified class in scratch. AppKit
draws the current root with its environment and full bounds proposal.
TirolPresent copies straight RGBA into premultiplied storage, clips to
bounds and draws the CGImage at the top left in either coordinate system.
The nonopaque host relies on AppKit to repaint the underlying view.
Unsupported content produces no image. The strict checker verifies the
drawRect thunk, independent root setter demand and CoreGraphics bindings
at ordinal 12, including a separate omission control.

Run after the checks above. Set DRAW_OUTPUT to the successful ui_draw
replay directory with the two-submit AppKit. Use a fresh kernel output.

```sh
git fetch origin refs/pull/674/head
C05_REPEAT=1 bash link/ui_image/font_kernel.sh "$scratch/two"
python3 -IB link/ui_image/presentation/replay.py \
  "$LAYOUT" "$RUNTIME" "$SRC" "$SDK" \
  "$k/stock/runtime/start/target/debug/tstart" "$scratch/two/seeded/kernel.elf" \
  "$CACHE" "$DRAW_OUTPUT/repeat/AppKit" "$scratch/out" "$scratch/redraw"
```

The guest runs a standalone Swift NSView drawing on white. It builds the
label from the real plus bitmap and GlyphLine, then uses the same
TirolPresent as the strict host build. The root is LabelContent<String>. Its didSet
invalidates the view and NSWindow.displayIfNeeded dispatches the redraw.
Scene<Content> directly subclasses NSView and reads its title through
a Caption constraint. The checker requires generic class and value
metadata bindings to SwiftCore and rejects dependencies outside the
standalone provider list. The Objective-C driver sends setTopDown:
and isFlipped with YES and NO before choosing the requested orientation.
The setter is a Swift witness for an imported Objective-C protocol.
The getter overrides NSView.isFlipped in Swift. The signed serial log must
contain exactly one successful round-trip marker before drawing.
The strict NSHostingView class uses top-down coordinates.

### L15 Boolean lowering

With only HostingKit imported, the minimal Swift override in
presentation/bool/Minimal.swift aborts during SIL generation with
`could not find Objective-C bridge type for type 'Bool'`. The diagnostic
suggests Foundation. Swift source 92e53ed5, lib/SIL/IR/Bridging.cpp
(getLoweredCBridgedType) requests ObjCBool for Objective-C methods
without an original Clang builtin pattern. include/swift/SIL/BridgedTypes.def
locates that type in ObjectiveC. The isolated L15 resource directory
lacks the module.

Both recipes compile the narrow ObjectiveC overlay into scratch. Its
frozen value holds a Swift Bool and both conversion functions inline in
the optimized clients. The checker requires the ObjCBool result in SIL
and a zero-extended i1 getter in LLVM IR. The driver separately checks
the target BOOL is C _Bool. There is no additional runtime image.
This only covers arm64 Darwin Boolean conversion, with no support for
signed-char BOOL targets or other ObjectiveC overlay types.

To reproduce the compiler failure as a negative control, set
`REPRO_MISSING_OBJC_BOOL=1` on the check.py invocation above. The checker
compiles the same minimal input without the overlay search path, verifies
the diagnostic in the scratch headers directory's omitted.log, then
runs the positive tests. Leave the variable unset for ordinary builds.

### Frame checks

For both layouts the normal view changes Add to I and the flipped view
changes I to Add. Expected surface hashes are 6cf0f0bcdf97d255 for Add
and 75db6fb8d2cd74a5 for I. Each boot checks both submissions, callback
order, exit 37 and every final 800×600 QMP pixel against the host labels.
An extra flush before invalidation consumes the second submission in
the stale controls. They must retain the initial pixels despite the
second callback. The two-submit experiment uses #674 in scratch only.

The signed test exercises the shared presentation function and real
AppKit invalidation. Executing generic NSHostingView, mounting native
children and drawing the application in the guest remain unverified.

## Generic label preflight on the host

After the strict build above, use the same arguments with its output
directory in place of STROKE_OUTPUT. Fetch both runtime revisions first.

```sh
git fetch origin refs/pull/739/head refs/pull/740/head
LAYOUT="$LAYOUT" python3 -IB link/ui_image/hosting/check.py \
  "$CACHE" "$RUNTIME" "$SRC" "$SDK" "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" \
  "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" "$OBSERVATION_OUTPUT" "$COMBINE" \
  "$COLOR_DIR" "$HOST_DIR" "$scratch/out" "$scratch/preflight"
```

The independent executable constructs NSHostingView<Label<Text, Image>>
and replaces the root. Its eight strong SwiftUI references bind to the
restricted framework exports. The executable links directly to SwiftUI,
SwiftCore, libobjc and libSystem. Use the pinned ui_draw AppKit and
Foundation at preflight time. They differ from the SDK link inputs.

The planner checks all signed image pages and the separately pinned
interpreter shape. Omitting Combine must fail with MissingDylib.
Both layouts resolve 109 images, 48 initializers and 301,724 fixups,
including all weak bindings. This exceeds the earlier 294,912 bound.
The checker combines the #740 loader and #739 frame selection in scratch.
It builds only the part of the host startup tool through K08 status
publication. It emits no descriptor or RAM files and boots no guest.

The 8,192-frame control fails mapping the store. Extended mode uses 8,647
of 9,216 pages. Images take 4,385, dyld takes three and the 69,473,896-byte
store takes 4,241. The stack takes 16, the 8,351-byte handoff one and
initial thread storage one. The guard is unmapped.

The diagnostic SwiftUI image and the numeric Swift CoreGraphics subset
remain host-only. There is no missing provider in this plan. It does not
execute initializers, resolve live generic metadata or display a window.
The signed standalone generic scene above exercises those AppKit callbacks
with the installed runtime independently of SwiftUI.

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

## Typed label runtime

Append `--typed` to the presentation/replay.py invocation above and use
a fresh output directory. This builds a standalone SwiftUI dylib from
runtime/Label.swift, ui_localized/Key.swift, GlyphLine.swift and the
FreeType and presentation objects. No diagnostic SwiftUI module or
framework is an input. The only previous render inputs are the two
independent host pixel references.

The earlier renderer relies on a private view graph, reflection over
tuple children and font files in /sample. The typed runtime instead
composes two BitmapContent values directly, centers them vertically
with four points of spacing and accepts a font path on the hosting view.
The display client supplies the seeded regular font. Missing fonts and
unknown symbol names must fail. NSBundle resolves the title, AppKit
provides the icon and FreeType paints the glyphs. The pinned AppKit
returns a rounded outline for the name plus. The checks verify that
bitmap unchanged. They do not establish fidelity to a system plus glyph.

The unchanged hosting/Client.swift compiled against this module and
bound exactly the eight names in hosting/imports.txt. It exited zero on
both signed layouts, exercising initialization, replacement and
invalidation. The separate display client subclasses NSHostingView to
paint the white background and count callbacks. Its super.draw renders
the current root. Both title orders on both slides matched the full QMP
frames 6cf0f0bcdf97d255 (Add) and 75db6fb8d2cd74a5 (I). All four stale
controls kept the first submission while still observing the second draw.
The display driver uses success exit 37. Each launch used 8,172 pages.

This is a source-level runtime for freshly compiled typed clients. Its
BitmapContent constraint and metadata are specific to this module. Do
not use it with clients compiled for the View graph. It is neither a
general SwiftUI replacement nor a Ghostty launch result.
