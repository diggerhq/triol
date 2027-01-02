# Layering, visibility and placement modifiers

Use the [routing recipe](../ui_routing/README.md) with `--layering` and a
fresh output directory. It implies `--accessibility` and every check that
implies.

Adds 19 strong names from Ghostty ordinal 22: overlay and background
decorations, opacity, hidden, hit testing, position (including the
out-of-line `View.position(_:)`), fixed size and aspect ratio. Coverage
goes from 529 to 548 of 654, still with four weak names. The modifier
structs keep the public stored layouts that Ghostty inlines. Their View
helpers are emitted into the client, matching Ghostty, which binds none
of them.

The separate Swift 6 consumer binds 18 names directly. As with
accessibility, converting `_HiddenModifier` to an existential binds its
witness table instead of the conformance descriptor Ghostty uses. Nine
support names are checked to lie outside Ghostty's imports: that table, the
`ViewModifier` protocol, direct metadata for four modifiers, the two
generic decoration accessors and the opaque descriptor for `position(_:)`.
The ARM64 replay pins 362 imports, 532 binds and 3034 rebases. The strict
client also links `libSystem.B.dylib`, because its value witnesses call
`bzero`; UT stays the last provider so the missing-UTType control still
drops exactly it.

`layout.patch` adds the layout rules. A decoration is proposed exactly the
content's size and never changes the content's extent. Opacity is clamped
and multiplies through nesting. Hidden keeps its extent and preferences
but drops its leaves. Disabled hit testing cannot be re-enabled by an outer
modifier or content shape. Position fills the proposal and centers the
child on the point. Fixed size proposes nil on the fixed axes. Aspect
ratio fits or fills, and a nil ratio uses the ideal size. Non-finite
opacity, position or ratio, and non-positive ratios, fail the layout.

`render.patch` changes copies of the painter, hit test and semantic tree.
Leaf opacity scales source alpha. Each text leaf is rendered from its own
runs, because decorations and ratio probes measure text out of paint order.
Hidden subtrees have no accessibility elements.

The Linux client checks the geometry, composited pixels (red at 0.5 over
white gives 255, 128, 128), hit testing, semantic elements and the failure
cases. Three mutations each fail one assertion: painting the background
in front, dropping the hit-test guard, and restoring ordered text pairing.
