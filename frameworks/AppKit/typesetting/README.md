# AppKit typesetting core (U04-2)

Private C11 core for the layout half of the text system that needs no
CoreText: UAX #14 line breaking, attribute runs, paragraph style and
incremental relayout of only the edited paragraphs. Glyph metrics come
through `TsMetrics` (`typesetting.h`); `tests/stub_metrics.c` is a
deterministic stand-in for Q03 until the real font path lands. U04
(`frameworks/AppKit/text`) is the intended consumer.

| File | Role |
| --- | --- |
| `typesetting.h` | Public API: classes, break opportunities, attributed text, styles, layout |
| `linebreak.c` | UAX #14 classes (subset table) and rules LB2–LB31 as a streaming pair table |
| `text.c` | UTF-16 storage with run-length attribute runs; replace and set-attributes edits |
| `layout.c` | Paragraph layout (wrap, indent, alignment, justify, spacing, truncation, clip) and `ts_relayout` |
| `tests/` | Stub metrics, vectors (`linebreak.txt`, `layout.txt`), runner with seeded edit fuzz |
| `check.sh` | Build, run, and require three negative-control mutants to fail named vectors |

## Run

```sh
frameworks/AppKit/typesetting/check.sh
CFLAGS='-fsanitize=undefined,address -fno-sanitize-recover=all' frameworks/AppKit/typesetting/check.sh
```

Needs only a C11 compiler (`cc`, or `CC=...`). No dependencies.

## Model

- Text is UTF-16 with run-length `TsRun`s over interned `TsAttributes`
  (font, size, paragraph style). Paragraph style is taken from the
  paragraph's first unit.
- Paragraphs end at LF, CR, CRLF, U+2029 or U+0085. U+2028, VT and FF
  force a line break inside a paragraph. Empty text, or text ending in a
  terminator, has a trailing empty paragraph.
- Lines and segments are stored relative to their paragraph, so an edit
  relays out only the paragraphs it touches (plus the previous one when a
  lone CR may join a following LF) and shifts later anchors. `stats`
  reports what was relaid and what was reused; the runner checks every
  incremental result against a full layout.
- Trailing spaces and terminators hang past the line width. Words longer
  than a line break at clusters (`TS_LINE_EMERGENCY`). Justification
  spreads extra width over interior spaces; the last line is left-aligned.
- Truncation (head, tail, middle) inserts U+2026 with the paragraph's
  attributes and records the elided range; clip marks the line.

## Limits

- Class table is a hand-written subset, not UCD `LineBreak.txt`; scripts
  outside it fall back to AL (unknowns resolve per LB1).
- Rules follow Unicode 15.0 numbering. 15.1 additions (LB15a/b quotation
  refinements, LB28a Brahmic aksaras) and LB30b for unassigned
  Extended_Pictographic are not implemented. LB25 uses the pair form.
- Grapheme clusters are approximated by CM/ZWJ/RI handling; no bidi, tab
  stops, hyphenation or shaping. These belong to Q03 or later children.
- Fixed capacities (`TS_*_MAX`); exceeding one returns `TS_OVERFLOW`
  and leaves the text unchanged.

## Native shaping (U04-2-2-1)

The optional `ts_layout_shaped` entry point keeps the original UTF-16
indices. A shaper supplies paragraph cluster boundaries and advances for
fitting, then receives each fitted range with its paragraph context.
`ts_relayout` retains the shaper and revisits only invalidated paragraphs.
