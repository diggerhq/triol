# ui_effects: compositing, blend, blur, rotation, shadow and mask

Nine of Ghostty's remaining strong SwiftUI imports: the effect modifiers that
its views and their styles apply. Coverage rises from 586 to 595 of 654.

| Imports | Behavior |
| --- | --- |
| `_CompositingGroupEffect` Mn | Paints the content into one offscreen layer and then applies opacity to the layer once. Per-leaf opacity would blend overlapping leaves instead. |
| `_BlendModeEffect` Mn | Composites the layer onto what lies under it with the W3C separable modes (`multiply`, `screen`, `overlay`, `darken`, `lighten`, `colorDodge`, `colorBurn`, `softLight`, `hardLight`, `difference`, `exclusion`) and non-separable modes (`hue`, `saturation`, `color`, `luminosity`). It also supports the Porter-Duff modes `sourceAtop`, `destinationOver` and `destinationOut`, plus `plusLighter` and `plusDarker`. |
| `_BlurEffect` Mn | A separable gaussian with σ = radius / 2, cut at 3σ, on premultiplied pixels. Without `opaque`, the blur spreads past the bounds. With `opaque`, it clamps at the edges and stays inside the bounds. |
| `_RotationEffect` Mn and ViewModifier WP | Rotates the painted content clockwise by the angle about a unit anchor, default center. Layout size is unchanged. |
| `_ShadowEffect` Mn and ViewModifier WP | Blurs the content's alpha in the shadow color, resolved in the environment's color scheme, offsets it by `x`, `y` and draws the content over it. The default color is black at 0.33 opacity. |
| `_MaskEffect` Mn and ViewModifier Mc | Multiplies the content's alpha by the mask's alpha. `mask(alignment:_:)` places the mask in a flexible frame. Accessibility sees only the content. |

`Compositing.swift` holds the frozen effect structs and their
`@_alwaysEmitIntoClient` modifiers. The Darwin `CGSize` comes from a C
header without `Equatable`, so `_ShadowEffect` compares its fields
explicitly. `layout.patch` adds an `.effect` geometry rule that fits its child into one `.composite` leaf, which holds the content
and mask placements in layer coordinates. `render.patch` turns the rasterizer
into a recursive painter. A composite leaf paints into an offscreen canvas
aligned to the parent's pixel centers, applies its effect, and is composited
back with the leaf's clips, opacity and blend mode. Plain leaves paint exactly
as before: every earlier layer's Linux check still passes unchanged.

**Linux checks** (`Host.swift`):
- grouped against per-leaf opacity, and unchanged layout sizes
- shadow equality by color, radius and offset
- hard and default shadows, shadow color scheme and soft falloff
- blur spread, symmetry, nothing beyond 3σ, and opaque blur
- rotation by 180°, 90° clockwise and about `topLeading`
- mask alpha, `mask(alignment:)` and mask accessibility
- blend modes `normal`, `multiply`, `screen`, `difference`, `darken`,
  `color`, `plusLighter`, `destinationOut`, `destinationOver`, and blending
  with nothing underneath

Nine mutations each fail at their own test:
- grouping ignores the layer's opacity (`Host.swift:45`)
- the shadow skips the color scheme (`:68`)
- the offset is dropped from the shadow (`:63`)
- shadow equality ignores the vertical offset (`:54`)
- opaque blur spreads like plain blur (`:83`)
- rotation turns counterclockwise (`:93`)
- the mask uses coverage instead of alpha (`:99`)
- accessibility reads the mask (`:105`)
- multiply takes the minimum (`:114`)

**Separate client:** `CompositingDemand.swift` at `-O` binds all nine names.
It stores each effect and erases the three conformances it needs. Its other new
names are `_MaskEffect` and `_BlendModeEffect` `VMa`, and `_ShadowEffect` and
`_RotationEffect` `VN`. The check adds these four to the Darwin exports and
requires them to lie outside Ghostty's SwiftUI imports. `ViewModifier` `Mp`
is already layering support.

**Wiring:** `ui_routing/check.py --effects` implies `--controls`. Coverage is
`(654, 133, 595, 4)`. Fixups are pinned at 380 imports, 555 binds and
3,464 rebases from two clean SDK replays of 88c9c649.

**Limits:**
- Rotation samples the nearest pixel, with no filtering.
- Blur approximates SwiftUI's kernel with a gaussian of σ = radius / 2.
- Shadow offsets round to whole pixels.
