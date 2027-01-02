# Hover and context menus

This layer targets the pinned Ghostty 1.4.0 ARM64 slice and #889 at
676f6412. Five strong SwiftUI imports at ordinal 22 occupy slots 1731–1733
and 1859–1860. The manifest contains those three hover metadata and
conformance names and the two contextMenu names.

In CyclingIconView, the caller stores the hover function and capture at
frame offsets -0x78 and -0x70 (0x10001dff8 and 0x10001dffc). The function
at 0x10001e7a8 forwards the Bool and captured state. The caller applies
onTapGesture next. At 0x10001e140 contextMenu receives a nonescaping
builder in x0/x1, view and optional button metadata in x2/x3, witnesses
in x4/x5, self in x20 and result storage in x8. The builder is evaluated
once per view construction. Only the optional button exists when an icon
is selected. The host supplies its action, including any pasteboard work.

## Local replay

Use the [transition check inputs](../ui_transition/README.md) including
UI_PAINT, FREETYPE_INCLUDE and FREETYPE_LIB. From research/cocotron-appkit:

```sh
python3 -IB link/ui_hover/check.py "$THIN" "$COLOR" "$NUMERIC/linux"
```

The checker builds #889's Linux layer with selection and transitions,
verifies the absence of all five names, then applies the patch to a scratch
copy and checks the resulting library and separate optimized client.
It checks pinned ARM64 instructions and Swift IR for the indirect call,
and runs the hover, layering, transition and selection CPU suites.
This is not a Darwin link or a guest input test.

## Shared build

* Add Hover.swift to the library sources for both targets. Apply
  `patch -F0 "$work/Layout.swift" "$LINK/ui_hover/layout.patch"`
  after ui_transition/layout.patch. No render patch is needed.
* Run Host.swift as a separate Linux client with -parse-as-library.
  Add HoverDemand.swift to the optimized client and imports.txt to the
  measured group. For #889 plus only this layer expect (654,164,626,4).
* Keep the conformance descriptor ending in Mc in the export list.
  Also export `_$s7SwiftUI20_HoverRegionModifierVAA04ViewE0AAWP`.
  Replace Mc with WP in the client demand only, since the optimized
  existential conversion references the witness table. The View protocol
  descriptor is already in the base. Measure final fixups on replay.

## Host contract

A host mounts one Tirol SPI PointerSession per LayoutResult. Supply move
coordinates in layout space. Call exit and dismiss before retiring the
snapshot. The last hittable placement wins. Inner and outer regions share
their identity across leaves, so sibling changes preserve the parent.
Effects use the original layout geometry. Empty space without a hit leaf
has no region. The host serializes events and an exit requested during
delivery runs after that transition.

A secondaryClick collects the innermost menu's ButtonControls in a separate
environment. Present menuLabels, then select a valid zero-based index or
dismiss. Selection closes the menu before forwarding press and release to
the control. Primary taps stay on GestureSession. The builder supports a
single view, an optional branch and button pairs. Native event forwarding,
menu windows, keyboard navigation and submenus are outside this CPU layer.

Original Apache-2.0 code using this repository's layout, hit testing, button
and gesture APIs, public SwiftUI API shapes and pinned caller observations.
