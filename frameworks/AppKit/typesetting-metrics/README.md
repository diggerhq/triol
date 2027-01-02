# U04-2-2 · CoreText metrics

Claimed on worker/U04-2-2 against [the brief](../../../first-wave/next/U04-2-2.md).
Host integration only. The coordinator owns the shared brief and queue.

The U04-2 scalar callback has no offset or text. For example, the first
U+1F469 in both "👩" and "👩‍💻" receives identical arguments. Even perfect
advances cannot stop its character wrapper breaking between the regional
indicators of 🇺🇸 at width 1. A separate full-layout entry point must supply
indivisible clusters and map the results back to logical UTF-16 offsets.

## Use

Supply a stable borrowed CTFontRef for each font id and integer point size
(1–4096). Geometry is in 26.6 points. Use `ct_metrics` for scalar-only
clients or `ct_layout` with a heap-allocated CtLayout for full shaping.
The latter accepts a valid TsText built by U04-2, including its limits on
paragraphs, lines and segments. Use ordinary representable style geometry.
Widths and cumulative advances above INT32_MAX/2 are outside this profile.

* ICU's root character iterator finds extended graphemes (UAX #29).
  Shape each hard span as one Q03 attributed CTLine. Accumulate advances
  by CTRun string index, combine graphemes covered by a ligature and
  difference rounded prefix sums to avoid accumulating rounding error.
* A private inclusion of the pinned layout.c gives each cluster one BMP
  token. Its two break queries use the original U04-2 opportunities
  projected onto safe starts and distinguish hanging spaces and separators.
  CRLF uses one NEL token to avoid joining a preceding lone CR. The wrapper
  maps all output ranges back to UTF-16. The pinned breaker remains the
  authority for wrapping, emergency breaks, alignment and truncation.
* Read logical lines and segments via ts_line_at and ts_segment_at.
  FriBidi resolves UAX #9 paragraph levels with automatic direction,
  then applies L1/L2 to each actual line. Equal adjacent levels form runs.
  For line i, visual[first[i]..first[i+1]) lists absolute cluster starts
  in display order, once per cluster. This covers the underlying text,
  including elided ranges. Use logical segments for ellipsis information.

## Check on Debian trixie

Install build-essential git python3 ca-certificates pkg-config libharfbuzz-dev
libfreetype-dev libicu-dev libfribidi-dev fonts-dejavu-core. From the repo root:

```sh
frameworks/AppKit/typesetting-metrics/check.sh
SANITIZE=1 frameworks/AppKit/typesetting-metrics/check.sh
```

An optional first argument supplies a cached Unicode 16 UCD.zip. The
digest is checked either way. The script archives U04-2 e369a4ec10,
Q03 c199b3ef18 and U04-2-1 9292e7ebbc into scratch, fetching missing
objects by SHA. It uses #347's license metadata and text with a new
Unicode 16 zip pin matching ICU 76 and FriBidi 1.0.16. I01 imports only
the two test files and licence in scratch. The checks compare every
boundary, resolved paragraph direction, non-X9 level and visual index.
See [host.log](host.log) for the input hashes and results.

U04-2 runs unchanged first. The replay reads its layout.txt inputs and
edits using the pinned parser helpers, converts distances to 26.6, and
maps both test font IDs to the same hash-checked DejaVu Sans. Synthetic
geometry assertions stay in the baseline. Real-width checks compare
unadjusted advances with CTLineGetTypographicBounds for standalone hard
spans and CTTypesetterCreateLine ranges for fitted lines. This preserves
Arabic joining context. Extracting [0,4) from the mixed sample as an
isolated string gives 26.89453 pt versus 25.89062 pt in context.
The two scratch mutants must fail emoji-zwj and bidi-line respectively.

## Scope and provenance

Full rebuild after edits only. Never call ts_relayout on the projected
result. The pinned ABI has no cluster hook. A cluster spanning attributes
uses its first attribute for segment and vertical metrics. The wrapper
retains hard-span shaping across soft wraps. A break inside a kerned pair
can differ from reshaping that range. U04-2's partial UAX #14 and natural
alignment behavior are unchanged. Visual indices do not paint glyphs.
DejaVu lacks some emoji, so these tests establish boundaries even for
missing glyphs. No guest, Apple, or color emoji rendering claim.

Original Apache-2.0 code using public [UAX #29](https://unicode.org/reports/tr29/)
and [UAX #9](https://unicode.org/reports/tr9/) interfaces. Host dependencies
include ICU and UCD (Unicode-3.0), FriBidi (LGPL-2.1-or-later, dynamically
linked), HarfBuzz (MIT-style), FreeType (FTL/GPL) and Debian DejaVu
Sans (Bitstream Vera terms plus public-domain additions). No external
sources, fonts, data or binaries are included. Q03's test CF/CG shims
remain in scratch.
