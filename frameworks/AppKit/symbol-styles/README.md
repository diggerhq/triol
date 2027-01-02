# U10-4-3: symbol text style, hierarchical, palette and multicolor configurations

The configuration layer that U10-4 (`frameworks/AppKit/symbols/`, PR #328) leaves out. It takes an `NSImageSymbolConfiguration`-like value and a layered symbol and resolves one (colour, opacity, transform) per layer. An adapter draws the result through U10-4's `trsym_render`. Plain C11, original code, Apache-2.0.

```sh
frameworks/AppKit/symbol-styles/check.sh          # clang by default; CC=gcc also works
TRSYM_DIR=<dir with trsym.h trsym.c glyphs.inc> frameworks/AppKit/symbol-styles/check.sh
```

U10-4 is not merged yet, so `check.sh` fetches `trsym.h`, `trsym.c` and `glyphs.inc` from the commit in `u10-4.pin` and checks their SHA-256. Once U10-4 is merged, it uses the in-tree copy and reports any drift from the pin.

## Files

| File | What it is |
|---|---|
| `trstyle.h`, `trstyle.c` | Resolver: text style table, factories, `trstyle_apply` (combining), `trstyle_resolve_size`, `trstyle_resolve_layers`, the layered symbol table. |
| `adapter.c` | `trstyle_draw`: renders each layer with `trsym_render` at the resolved size times the layer scale, places it, and composites source-over into RGBA. It also returns each layer's placed coverage. |
| `vectors.tsv` | 70 machine-readable vectors (v=0): 44 `text`, 13 `apply`, 13 `layers`. |
| `tests/check.c` | Runs the vectors, then the adapter checks. |
| `check.sh` | Positive run plus three negative controls. |
| `u10-4.pin` | U10-4 commit and file hashes the adapter is tested against. |

## Model

- **Size source.** `configurationWithTextStyle:(scale:)` sets a text style, which supplies point size and weight from the table below. `configurationWithPointSize:weight:(scale:)` sets them explicitly. When configurations are combined, the size source the applied configuration specifies replaces the other one. Scale is independent, and the applied scale wins when it is set.
- **Rendering.** `configurationWithHierarchicalColor:`, `configurationWithPaletteColors:` and `configurationPreferring{Monochrome,Hierarchical,Multicolor}` set a mode. An applied mode replaces the base mode and its colours. If no mode is set, the symbol renders monochrome.
- **Per layer.** Layers are listed in drawing order (back to front), and each has a hierarchy level: primary, secondary or tertiary.
  - Monochrome: every layer uses the tint colour at opacity 1.
  - Hierarchical: every layer uses the hierarchical colour (or the tint when none is given), at opacity 1, 0.5 or 0.25 by level.
  - Palette: each layer takes `colors[level]`; with fewer colours than levels, the last one repeats.
  - Multicolor: each layer uses its annotated fixed colour, or the tint for layers marked tint or left unannotated. A symbol with no multicolor data falls back to monochrome.
- **Transform.** Uniform scale about the centre, then a move in ems of the canvas. The canvas is the full symbol's square, the size U10-4 renders at scale 1.

Text styles (macOS built-in text styles, Apple HIG, Typography):

| Style | pt | Weight |
|---|---|---|
| largeTitle | 26 | regular |
| title1 | 22 | regular |
| title2 | 17 | regular |
| title3 | 15 | regular |
| headline | 13 | bold |
| body | 13 | regular |
| callout | 12 | regular |
| subheadline | 11 | regular |
| footnote | 10 | regular |
| caption1 | 10 | regular |
| caption2 | 10 | medium |

## Negative controls

| Fault flag | What it breaks | Named vectors that fail |
|---|---|---|
| `TRSTYLE_FAULT_PALETTE_SWAP` | Palette colours assigned in reverse level order | `palette_three_colors` and 3 more, plus `ADAPTER_COLOR` on the drawn palette case |
| `TRSTYLE_FAULT_HIER_INDEX` | Hierarchical opacity read from drawing position, not level | `hierarchical_three_layer`, `hierarchical_prefer_uses_tint` |
| `TRSTYLE_FAULT_STALE_POINT_SIZE` | An applied text style keeps the base point size | `apply_text_style_over_point_size`, `apply_text_style_keeps_scale` |

## Tirol's choices (not measured on a Mac)

- The hierarchical opacities 1, 0.5 and 0.25.
- The palette fallback when there are fewer colours than levels.
- Which of text style and point size wins under `configurationByApplyingConfiguration:`.
- Layers do not knock each other out, so monochrome of a filled back layer hides the layers above it. Symbols that need cutouts must draw them in their glyph (U10-4 erasers).
- The three layered symbols (`tirol.*`) are Tirol's own compositions of U10-4 glyphs. They exist to exercise the modes and are not SF Symbols names.
