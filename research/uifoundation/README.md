# N01-2-2 · Darling UIFoundation on Linux

Only **NSTextTab** passed. Seven of the 141 app/class pairs missing in
[#310](https://github.com/diggerhq/triol/pull/310) therefore have a host
behaviour probe. No guest link or application compatibility is established.

Run from the repository root on Debian trixie amd64 with git, ca-certificates,
python3, clang, gcc, libgnustep-base-dev and libgnustep-gui0.32 installed.

    python3 research/uifoundation/check.py

Use `--repo /path/to/darling` to read the pinned Git objects locally.
`--record` intentionally regenerates report.json. All compilation and I01
imports happen in a fresh temporary directory. No Apple SDK is used.

## Reading report.json

Ranks are within E04 owner tables. The 27 AppKit text classes cover 181
app/class pairs. baseline.json records the missing subset from #310's
`subsystems.text.demanded_missing` at the named commit. NSAttributedString
is a separate Foundation row for the drawing question. Its 25 bindings do
not measure use of drawing selectors. No drawing category was found.
The two supporting units test compilation of drawing context and font keys
separately from the presence of classes. NSCTFont's forwarding methods do
not supply NSFont.

A build failure gives the first missing header when compiling the primary
implementation against GNUstep Base and the imported includes. A blocked
row has no corresponding implementation in this slice. No subsequent
stage is inferred. Seven classes first need AppKitIvarLayout.h. Storage
needs Foundation/NSRangeEntries.h and layout needs AppKit/NSGlyphGenerator.h.

Only the tab unit receives the two original host declaration headers.
They declare a fragile-runtime layout and enum values for this experiment.
The class token is renamed to TirolDarlingTab for both translation units
so GNUstep GUI can resolve NSParagraphStyle without providing the tested
class. The probe checks fractional position, center and right tab mappings,
empty options and both comparison directions. It does not test natural
alignment, serialization, paragraph defaults, or the Darwin ABI.

## Source and licence boundary

spec.json selects the exact Git subtree. Five unclassified files (including
CMakeLists.txt) are excluded by path. The root GPL text is staged separately
under LICENSES/COPYING so it cannot set a default for unclassified files.
I01 imports 220 GPL-3.0-or-later and 24 MIT source/build files plus that
licence text. Its per-file output must match SPDX.json byte for byte.
The source stays unmodified under upstream terms. The temporary NOTICE and
A11 sidecar accompany the temporary import. No upstream source or binaries
are shipped here. Removing the tab scan entry must produce UNRECORDED_FILE.
