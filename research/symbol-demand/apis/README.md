# U10-4-2-2 · Additional symbol-name sites

Linux host survey of the 34 E01 releases for [U10-4-2-2](../../../first-wave/next/U10-4-2-2.md).
The PR on `worker/U10-4-2-2` holds the claim and worker return.

## Reproduce

Run from the repo root with Python 3.10+. The full replay also needs curl,
tar, bzip2 and 7zz with DMG support. No application is executed.

The base lacks both prerequisite trees. Until they merge, stage their files
in scratch. The brief's `5318f77b0c` does not resolve. The actual #363 head
at collection time was `5318f77b322f13eae252fb4b5983960a74a5df0c`.
After the prerequisites land, omit this block to read the merged files.

```sh
export U10_INPUT=$(mktemp -d)
git fetch origin refs/pull/363/head refs/pull/328/head
git archive 5318f77b322f13eae252fb4b5983960a74a5df0c research/symbol-demand | tar -xC "$U10_INPUT"
git archive 41d5830e7242b2643870bd6d0c9d1493f3bd9e74 frameworks/AppKit/symbols/names.tsv | tar -xC "$U10_INPUT"
```

```sh
research/symbol-demand/apis/check.sh --offline
export TIROL_V2_CACHE=$(mktemp -d)
research/symbol-demand/apis/check.sh --corpus
```

The corpus check fetches and verifies the E01 pins, extracts each archive in
scratch and compares all three tables byte for byte. To regenerate, run
`python3 -IB research/symbol-demand/apis/scan.py --out DIR`. Both input
tables and the E01 manifest are digest-checked to surface changes.

## Reading the results

U10-4-2 publishes a demand list and has no separate catalogue lookup.
Use its 275 published names as the bounded allowlist, removing any explicit
U10-4 exclusions. This is a proxy for the catalogue. For example, MarkEdit's
`plus.square` and `curlybraces.square` fall outside it. Absence says nothing
about availability on macOS.

- `names-apis.tsv` records each qualifying site. The site is an unslid arm64
  call address or an RFC 6901 document pointer. Keep repeated sites when
  counting evidence, deduplicate by name when counting demand.
- `custom-apis.tsv` cites the matching asset in `detail`. A matching
  FACETKEYS entry or loose image stem in the archive takes precedence for
  NSImage(named:), even on an allowlist collision. This conservative match
  can cross bundle boundaries. It does not simulate AppKit lookup.
- `notes-apis.tsv` records unparsed files, unresolved arguments, non-string
  image fields, and outside-list calls and AppIntents values. Generic plist
  strings outside the list are ignored.

The scanner uses U10-4-2's arm64 decoder and stub resolver. It requires an
NSImage class bind, imageNamed: selector and constant x2 (including a known
Swift bridge), or the exact observed AppShortcut initializer with a String
in x3/x4. The latter is cross-checked against extract.actionsdata. Linear
propagation can miss wrappers, register spills and dynamic receivers or
misinterpret control-flow joins. JSON and XML/binary plist AppIntents
metadata require systemImageName. Ordinary plists use image, symbol and
icon key suffixes to avoid counting unrelated strings such as titles.
OpenStep plists and arbitrary key names are outside this pass.

## Pinned run

Eight names at 11 sites. Stats supplies seven plist sites. MarkEdit supplies
two names observed in both metadata and code. No Info.plist or NSImage
site qualified. The 44 matched asset calls are listed separately. The 108
notes cover 76 unresolved calls, 12 non-string fields, 12 unreadable plists
(11 TextMate, one MacVim), one x86-only image and seven outside-list sites.
