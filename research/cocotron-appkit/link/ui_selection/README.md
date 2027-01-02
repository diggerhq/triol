# SwiftUI text selection

Ghostty 1.4.0 (83fb9562) applies `.textSelection(.enabled)` to individual
labels and containers in About, ConfigurationErrorsView and update views.
Six strong imports at ordinal 22 occupy slots 1754–1757 and 1877–1878.
At 0x10001903c the enabled initializer returns indirectly in x8. At
0x1000190a0 the style is indirect in x0, metadata and witnesses use
x1–x4, the view is in x20 and the opaque result uses x8.

## Integration on #882

* Add Selection.swift and Session.swift to both SwiftUI source lists.
  After generating View.swift in each scratch directory, run
  `patch -F0 -p1 -d "$work" -i "$LINK/ui_selection/view.patch"`
  with LINK absolute. This changes one Text leaf dispatch and leaves
  Text storage and attributed run resolution intact.
* Add Host.swift with -parse-as-library to Linux clients, SelectionDemand.swift
  to the ARM64 client and imports.txt to the export set. This adds six to
  #882's 610 strong names. Measure fixups in the combined build.
* Mount with the Tirol SPI TextSelectionSession. A host supplies a selectable
  leaf index and extended grapheme offset to begin, then extends the range.
  Read selectedText for copying and redraw to get highlighted CPU text runs.
  A fresh mount clears selection. Within a snapshot the nearest setting wins,
  including disabled containers and enabled children. A changed string at
  the selected index clears the range on redraw.

Selection stays in one leaf, including joined and attributed runs. The
highlight changes the selected foreground to blue (orange for blue runs).
The host supplies hit testing, input events and pasteboard delivery. This
unit does not hook guest events or implement cross-label dragging.

## Independent checks

From the repository root with Swift 6.4.2, LLVM 21 and the verified slice:

```sh
LINK=research/cocotron-appkit/link
git show 40ccccf0578dc4c3249fd66eed5e497643b0fe65:$LINK/ui_color/Color.swift > "$scratch/Color.swift"
python3 -IB "$LINK/ui_selection/check.py" "$THIN" "$scratch/Color.swift"
```

The Linux client uses #882's patched Text, Foundation AttributedString,
the existing view graph, Color and Font, and Linux Foundation's CGFloat.
It checks actual run boundaries and foreground changes. A second build
removes the environment guard and must fail. The ARM64 object diagnostic
uses the View protocol and environment without platform leaf types, checks
the modifier's indirect conventions, and compares a separate consumer with
the provider and an omission build. It does not link the SDK or execute
Darwin code. The shared build runs the complete graph.
