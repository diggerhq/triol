# U10-4 system symbols

This directory holds the symbol set and `NSImageSymbolConfiguration` model behind
`+[NSImage imageWithSystemSymbolName:accessibilityDescription:]`, in plain C11.
U10 (`frameworks/AppKit/appearance/`) can consume it. All outlines are Tirol's
own vectors on a 16×16 grid. Nothing comes from Apple artwork or SF Symbols data.

| File | What |
|---|---|
| `names.tsv` | Demanded names: every literal name the pinned E01/E04 corpus passes to the selector, with app counts. Status is `symbol` (must resolve) or `excluded:<why>` (must return nil). |
| `tools/names.py` | The original arm64 call-site scanner that produced `names.tsv` (`corpus`, `check` for drift, `lint` offline). |
| `glyphs.txt` | Outline source: one line per symbol, built from primitives (line, polyline, polygon, arc, ring, disc, ellipse, rounded box, frame, tooth ring) and erasers. |
| `tools/glyphs.py` | Compiles `glyphs.txt` to `glyphs.inc` (committed; `--check` fails on drift). |
| `trsym.h`, `trsym.c` | Lookup (unknown name → -1, i.e. nil), configuration combine/resolve, NSFontWeight → weight step, and the renderer: signed distances composited in order, with analytic coverage on 2×2 subsamples. |
| `vectors.tsv` | Configuration combining, defaults and weight-mapping vectors. |
| `hashes.tsv` | Frozen SHA-256 per symbol over 27 renders (13/18/26 pt × light/regular/bold × small/medium/large). |
| `tests/check.c`, `check.sh` | The check and two negative controls. |

## Model

- A configuration has optional point size, weight and scale. `apply(base, applied)` keeps the base and overrides each field that `applied` specifies. `resolve` fills in the defaults: 13 pt, regular, medium. These defaults are Tirol's choice and were not measured on a Mac.
- Pixel size is `round(pt × scale × backing)`, with scale small 0.8, medium 1.0 and large 1.25. The baseline sits `round(size × 2.5/16)` pixels above the bottom edge.
- Weight multiplies stroke width: 0.35, 0.5, 0.7, 1, 1.15, 1.3, 1.5, 1.75, 2.0 from ultraLight to black. Fills grow by `0.35 × (factor − 1)` grid units. Erasers keep their size.

## Check

```sh
frameworks/AppKit/symbols/check.sh                           # clang, python3
TIROL_U10_4_CORPUS=1 frameworks/AppKit/symbols/check.sh      # also rescan the corpus (7zip, bzip2)
```

The check covers:
- Every `symbol` row resolves and every excluded row returns nil.
- Every vector holds.
- Each symbol renders non-empty at all 27 configurations.
- Ink satisfies light < regular < bold. Across all nine weights, ink never drops.
- The bounding box grows with point size (by the size ratio, ±2 px + 10%) and with scale.
- The baseline matches the formula and never drops as size or scale rises.
- Hashes match.

Negative controls:
- `-DTRSYM_FAULT_BASE_WINS` must fail `VECTOR_FAIL apply_overrides_point_size`.
- `-DTRSYM_FAULT_BOLD_THIN` must fail `STROKE_ORDER gearshape …`.
