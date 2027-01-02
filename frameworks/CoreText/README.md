# frameworks/CoreText (Q03)

Original C11 CoreText for Tirol: CTFont, CTFontDescriptor, CTFontCollection, the
font manager, fallback cascades, CTLine/CTRun, CTTypesetter, CTFramesetter/CTFrame
(rectangular paths), bidi, shaping and glyph outlines.

| Piece | How |
|---|---|
| Shaping | HarfBuzz, cluster level *characters* (marks keep their own string index), unhinted font units scaled by size/upem |
| Outlines, names, metrics | FreeType (`FT_LOAD_NO_SCALE`), hhea ascent/descent/line gap |
| Bidi | ICU `ubidi` (paragraph default LTR, line levels), runs reordered with UAX #9 rule L2 |
| Line breaking | ICU `ubrk` line and character iterators, greedy fit |
| Fallback | attribute font, then its `kCTFontCascadeListAttribute`, then the default cascade (Noto Sans, Arabic, Hebrew, Devanagari, Thai, SC, Liberation Sans); marks, ZWJ and variation selectors stay with the preceding font |
| Fonts | loaded from `$TIROL_CT_FONT_PATH` (default `/usr/share/tirol/fonts`) and `CTFontManagerRegisterFontsForURL` |

Only open fonts: Noto, Inter and Liberation (OFL-1.1). None are committed;
`tests/fonts.json` pins each by URL and sha256.

## Apple font names

Apple names resolve to open families. Helvetica, Arial, Times, Times New Roman,
Courier and Courier New map to Liberation Sans/Serif/Mono, which are
metric-compatible (same advance widths). The others only cover the script and
are **not** metric-compatible: Menlo/Monaco/SF Mono → Liberation Mono, the system
UI font/SF/Lucida Grande → Inter, Geeza Pro → Noto Sans Arabic, Arial Hebrew →
Noto Sans Hebrew, Kohinoor Devanagari → Noto Sans Devanagari, Thonburi → Noto
Sans Thai, PingFang/Hiragino/STHeiti → Noto Sans SC. An unknown name gets the
default face (Liberation Sans, as Helvetica).

## Unsupported

These link and then trap: on the guest `movz x16,#index; brk #0x4c12` (T0
UNSUPPORTED), on the host `Q03 UNSUPPORTED ct_<name>` and abort.
Indices as in `TirolCTUnsupportedName`: truncated line, justified line, line and
run image bounds, paragraph styles, font tables, variation axes, fonts from CGFont,
non-rectangular frame paths, vertical orientation, and
`CTFontCreateCopyWithAttributes` with a descriptor.

## Tests

`./check.sh` (Debian trixie; packages in its header) fetches the fonts, builds with
`-Werror`, and runs:

1. **Positive:** `tests/ct_dump` lays out the frozen corpus (`tests/corpus/corpus.txt`:
   Latin, Greek, Cyrillic, Arabic with harakat, Hebrew, Devanagari, Thai, CJK,
   mixed bidi, cascade fallback, kerning) through the public API and must match
   `tests/reference.py` on run fonts, ranges, glyph ids and string indices exactly
   and on positions, advances and width within 1/64 pt. The reference shares no
   code with the library: it shapes the corpus's annotated runs with the stock
   `hb-shape` CLI and does its own L2 reordering.
2. **Negative:** one Arabic string index changed in the reference must FAIL; a build
   with grapheme cluster level (`-DTIROL_CT_FAULT_CLUSTER=1`) must FAIL.
3. `tests/ct_unit`: aliases and metric compatibility, glyph lookup, fallback,
   descriptors, outlines, line offsets and hit tests, flush, draw recording,
   typesetter breaks, frames; each with a negative case. Every unsupported entry
   point must trap.

`tests/ct_dump.c` uses only calls that exist on macOS, so the same corpus can be
laid out by Apple CoreText with the same fonts (see `tests/mac/README.md`).

## Stubs (until the prerequisites land)

- `tests/stubs/cf`: the CoreFoundation subset CoreText needs (the CoreFoundation
  ticket is not merged).
- `tests/stubs/cg`: CoreGraphics paths and a recording context (Q01).
- Host ICU 76 in place of R04; HarfBuzz 10.2 and FreeType 2.13 from Debian
  packages in place of an I01 import.
