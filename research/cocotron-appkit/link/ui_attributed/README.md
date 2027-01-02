# ui_attributed: Text from AttributedString

Five of Ghostty's remaining strong SwiftUI imports: `Text.init(_:)` taking
`AttributedString`, and SwiftUI's font and foreground color attribute keys.
Coverage rises from 605 to 610 of 654.

| Imports | Behavior |
| --- | --- |
| `Text.init(_: AttributedString)` | Keeps the string. When drawn, it splits the string into maximal runs of characters with the same font and color attributes. |
| `AttributeScopes.SwiftUIAttributes.FontAttribute` ON and AttributedStringKey Mc | Key `SwiftUI.Font`. A run's font attribute replaces the inherited or modifier font. Weight modifiers such as `.bold()` still apply on top of it. |
| `AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute` ON and AttributedStringKey Mc | Key `SwiftUI.ForegroundColor`. A run's color attribute replaces the inherited or modifier color. |

`Attributed.swift` adds the scope struct and both keys as extensions of
Foundation's `AttributeScopes`. The keys are `@frozen`, because Ghostty binds
their metadata (`ON`) directly. Attribute values must be Hashable, so `Font`
and `Color` gain `Hashable`. The hashes use only what equality keeps: a font's
resolved size and design, and a color's light components.

`text.patch` gives `Text` an `attributed` case and resolves it into runs. Runs
split on extended grapheme clusters, so emoji sequences stay whole. An empty
string gives one empty run, like an empty verbatim Text. Joined texts keep
their own runs. The patch is applied to a fresh copy of `ui_text/Text.swift`
on every build, and the original is checked unchanged.

**Shared Foundation only:** `AttributedString`, `AttributeScopes` and
`AttributedStringKey` come from the shared Foundation (#869 in #857's build).
SwiftUI defines only its own keys and conformances. A stand-in would be a
second definition, so `--attributed` refuses to run without
FOUNDATION_OUTPUT. With it, SwiftUI must not export any `$s10Foundation`
symbol, and every Foundation name that the separate client takes must be a
direct export of the shared Foundation. The Linux build uses the real
Foundation.

**Linux checks** (`Host.swift`):
- both key names
- overlapping font and color spans on "Hello world", giving four runs
- attributes over `.font`, `.foregroundColor` and `.bold()` modifiers
- environment font and color where no attribute is set
- plain and empty strings
- "a👩‍👩‍👧é!" with a different color per grapheme
- joining with `+`
- equal fonts and colors in a Set
- pixels: red "M" columns lie left of blue "M" columns

Seven mutations each fail:
- the font attribute is ignored (`Host.swift:48`)
- the color attribute is ignored (`:49`)
- the whole string is one run (`:47`)
- every character is its own run (`:47`)
- an empty string gives no runs (`:70`)
- the font key is named `Font` (`:39`)
- the color hash is random (`:87`)

The Darwin-side resolve logic, keys and `AttributedDemand.swift` also
type-check against #869's own `AttributedString.swift` (1f0e464d).

**Separate client:** `AttributedDemand.swift` styles a span with both keys
and returns `Text(text)`, as Ghostty's command palette highlights matches.

**Wiring:** `ui_routing/check.py --attributed` implies `--timeline` and needs
FOUNDATION_OUTPUT. Coverage is `(654, 148, 610, 4)`. Fixups stay unpinned
until the shared-Foundation SDK replay measures them.
