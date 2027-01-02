# ui_controls: toggles, links, progress and help

Twelve of Ghostty's remaining strong SwiftUI imports: the leaf controls in its
settings, update and about views. Coverage rises from 574 to 586 of 654.

| Imports | Behavior |
| --- | --- |
| `Toggle<Text>.init(_:isOn:)`, `Toggle` Mn | A checkbox: a 14 point box six points left of the title. Clicking flips the binding on release inside, through a plain button. Off draws an edge around a light or dark well; on draws an accent box with a white check. Accessibility sees one button labelled by the title, valued `1` or `0`. |
| `Link.init(destination:label:)`, `Link` Mn and View Mc | A plain button whose label takes the accent unless it picks its own color. A click opens the destination through the `openURL` action of the environment where the link appears. |
| `ProgressView<EmptyView, EmptyView>.init(value:total:)`, `.init()`, `ProgressView` Mn | With a value: a six point capsule track across the offered width, filled in proportion to `value / total`, clamped to 0...1. A nil, non-finite or non-positive total leaves only the track. Without one: a 16 point ring with a quarter arc in the accent. |
| `help(_:)` for `LocalizedStringKey` and `StringProtocol`, with their opaque descriptors | The element's accessibility help, kept beside its label and value. String literals take the key overload. |

Controls.swift composes existing layers: Button, stacks, shapes, strokes and
trims, GeometryReader and accessibility attachments. It needs no layout,
render or input patch.

**Linux checks** (`Host.swift`):
- toggle clicks, releases outside, accessibility, size and pixels in light and dark
- link opening through the environment, and link color
- bar fill, proportion against total, clamping, empty values and size
- ring size and colors
- help hints, including on a toggle

Five mutations each fail at their own test:
- the toggle always turns on (`Host.swift:64`)
- the link opens through the default action (`:99`)
- the ring arc is drawn in full (`:130`)
- the key overload of help sets the label (`:134`)
- the bar ignores `total` (`:115`)

**Separate client:** `ControlsDemand.swift` at `-O` binds all twelve names.
Its only other new names are the metadata accessors of the types it stores:
`Toggle`, `Link` and `ProgressView` `VMa`. Link's `URL` parameter also needs
`Foundation.URL` metadata (`_$s10Foundation3URLVMa`). Ghostty binds it
strongly from Foundation, ordinal 4. The strict client finds it in the `URL.o`
stand-in linked into SwiftUI, so SwiftUI must export it. The check adds all
four to the Darwin exports and requires them to lie outside Ghostty's SwiftUI
imports. It also checks that Ghostty's single bind of the URL accessor is
strong and at ordinal 4. Separately, `ui_routing/check.py` checks that the
strict client binds the URL accessor strongly once, and that its own ordinal
for it names the SwiftUI provider's install name.

**Wiring:** `ui_routing/check.py --controls` implies `--field`. Coverage is
`(654, 124, 586, 4)`. Fixups are pinned at 380 imports, 554 binds and 3,338 rebases from two fresh SDK replays of ff6b3f80.

**Limits:**
- The ring is still; there is no spin until timeline views land.
- `help` shows no hover tooltip until hover regions land.
- An indeterminate bar does not animate.
