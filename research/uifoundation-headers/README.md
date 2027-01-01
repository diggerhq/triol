# N01-2-2-1 · UIFoundation text header measurement

Claimed against [N01-2-2](https://github.com/diggerhq/triol/commit/e73595df1543f4724c342e394703e82ce5b9c3b3). Linux host compilation only.

All seven classes now reach `CoreFoundation/CFData.h` through
`AppKitIvarLayout.h` → `QuartzCore/LegacyIvarLayout.h` →
`Foundation/NSLegacyIvarAccess.h`. None compile (0/41 app/class pairs).
NSTextStorage also gets past `Foundation/NSRangeEntries.h` to the same
blocker (0/7 additional pairs). [report.json](report.json) lists every
pair by class and E04 app ID. Each app inherits its class's object build
result. No apps run. The predecessor's NSTextTab probe still passes.

## Reproduce

On Debian trixie amd64 with git, tar, ca-certificates, python3, clang,
gcc, libgnustep-base-dev and libgnustep-gui0.32, run from the repo root

    python3 research/uifoundation-headers/check.py

Use `--cache DIR` for local Git repositories named triol, darling, cocotron
and foundation containing the pinned objects. Use `--record` only to
regenerate this ticket's evidence. The check loads the predecessor's
unmodified stage and measure functions from a temporary Git archive.
It verifies the original report, repeats with the I01 imports on CPATH,
then repeats with only AppKitIvarLayout.h withdrawn. All eight must name
that missing file first. The same report comparison must reject a changed
NSGlyphInfo compiled count. The pinned measurement stops on unexpected
compiler errors or a new object build that needs link coverage.

## Import boundary

The two specs select Darling's exact submodule revisions. The AppKit set
starts at the imports in UIFoundation-ExtraIvars.h and NSTextStorage.h
and follows AppKit includes. Adding the unrelated NSAttributedString.h
also exposed a GNUstep NS_STRING_ENUM parse error in NSTextAttributeKeys.m.
The Foundation set includes the layout helpers, NSRaise and NSRangeEntries.
I01 checks the scratch trees and writes their notices and provenance.
The report records the per-file digests and grants. Layout headers carry
GPL-3.0-or-later despite Cocotron's MIT root. Each scan includes Darling's
GPL text separately. No SDK, external source or objects are checked in.

Proposed N01-2-2-1-1 (`research/uifoundation-cfdata/`) should supply
scanned open CFData headers, then measure the GNU runtime's support for
the associated-object calls in NSLegacyIvarAccess.h. To isolate the first
failure, compile a single import of `<AppKit/AppKitIvarLayout.h>` with
the same CPATH and GNUstep flags as the measurement.
