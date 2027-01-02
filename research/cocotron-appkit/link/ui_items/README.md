# Stack items: spacers, dividers, ForEach, IDView and zIndex

Use the [routing recipe](../ui_routing/README.md) with `--items` and a fresh
output directory. It implies `--layering` and every check that implies.

Adds 13 strong names from Ghostty ordinal 22: `Spacer`, `Divider`, `ForEach`
(the key-path initializer and the `content` setter), `IDView`, the zIndex
trait (`ZIndexTraitKey` and `_TraitWritingModifier`) and the existing
`Optional: View` conformance. Coverage goes from 548 to 561 of 654, still
with four weak names. `Spacer` and `IDView` keep the frozen stored layouts
Ghostty inlines. `zIndex(_:)` and `_trait(_:_:)` are emitted into the
client, as Ghostty binds neither.

The weak `ForEach.create(_:id:content:)` is left out. Darwin mangles it as
an extension declared in a module other than ForEach's own
(`ForEachVAAE6create…`), which a single-module build cannot produce.

The separate Swift 6 consumer binds all 13 names. Fourteen support names
are checked to lie outside Ghostty's imports. Ghostty instantiates the
generics from mangled names, but the consumer calls the metadata
accessors, the inlinable `IDView` and `_TraitWritingModifier` initializers,
`ForEach`'s View conformance, the Spacer and Divider witness tables, and the
`_ViewTraitKey` descriptors. `zIndex` and `_trait` are emitted into the
client and call the generic `View.modifier`. The first ARM64 replay showed
that the strict client does not link without that export. The check now
exports it and requires the consumer to bind it. The fixup counts are printed rather than
pinned until the first ARM64 replay, and the check exits non-zero after all
other checks pass until they are pinned.

`layout.patch` changes the lined (horizontal and vertical) stacks:

- Other children are measured first.
- Dividers are then one point thick and span the proposed cross extent, or
  the widest other child when there is no proposal. Dividers tint a tenth
  of the primary color for the color scheme.
- Spacers share the main-axis space left after the stack spacing, and
  larger minimums are settled first. With no main-axis proposal, a spacer is
  its minimum (8 by default). A spacer has no cross extent and no leaves.
- Outside a lined stack, a spacer takes its proposal and a divider is a
  horizontal line.
- Children paint in ascending zIndex, with ties in declaration order.
  Positions and preference order are unchanged. The trait is read through
  single-child modifiers, but not through nested stacks, scroll views or
  decorations.
- Other traits lay out as their content.

`ForEach` contributes one stack item per element list item, and each item
carries the element's identifier as a scroll target. Alone, it overlays its
items like a group. `IDView` is a scroll target like `id(_:)`.

`Host.swift` checks spacer sharing, minimums, invalid minimums, divider
extent and tint in both schemes, ForEach order and its settable content,
scrolling to element and IDView targets, zIndex pixels and leaf order, and
optional content. Four mutations each fail it:

- Spacers fixed at their minimum fail `:40`.
- Dividers ignoring the cross proposal fail `:68`.
- ForEach without targets fails `:104`.
- Declaration-order painting fails `:116`.
