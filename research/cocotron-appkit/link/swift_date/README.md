# Swift Date for Ghostty

Use #857's single resilient Foundation compilation. Append these options
to swift_foundation/build.py, with DATE pointing here.

    --source "$DATE/Date.swift" --include "$DATE/interop"

Carry the same include path to consumers of Foundation.swiftmodule. Only
Date.swift belongs in the framework. Do not include diagnostic/ in the SDK.
The Darwin path uses existing CoreFoundation, Objective-C and Foundation
objects. The Linux-only imports are for a separately named test library.

## Checks

Run with Python 3.12, Swift 6.4.2, LLVM 21 and the pinned Ghostty 1.4.0
ARM64 executable from integration/ghostty. The optional second command
only checks the shared build's install name and direct exports.

    python3 -B check.py "$THIN"
    python3 -B check.py "$THIN" --linked "$OUT/Foundation"

The Linux client brackets the clock with CLOCK_REALTIME and compares
abbreviated dates and numeric JSON with system Foundation in UTC and
America/Los_Angeles. It tests negative and fractional timestamps, strict
ordering, expiry arithmetic, three NSDate conversions and wrong JSON
type. Omitting the test provider must fail the client link. Linux
Foundation emits library evolution warnings. The Linux formatter is
the local DateFormatter using the same yMMMd template.

The diagnostic uses ../swift_interface.py and a minimal NSObject declaration
to emit a Mach-O object and a separate Swift client, never a guest library.
The matrix agrees with strong ordinal 4 entries 528–545 in the pinned slice.
All 18 definitions and independent client imports must match. Selected
llvm-objdump --macho -d observations, addresses in hex, guide the IR checks.

- 100068c24 sets x8 for Date(). At 100159d18–24 addingTimeInterval
  receives d0, a result pointer in x8 and self in x20.
- 10006ba90–98 and 100159b6c–74 pass pointers in x0 and x1 for < and >.
- 1000d1c3c–48 rejects nil and sets x8 before bridging from NSDate.
  At 100159818–1c the reverse bridge takes self in x20.
- 1000d254c–68 uses x8 for each style getter, then x0 and x1 for the
  style arguments and x20 for the date. Only abbreviated date with time
  omitted is supported. There is no hard-coded locale or zone.

## Dependencies and provenance

Darling 2e20fd3d pins CoreFoundation d11dc471. CFDate.c:98 implements
CFAbsoluteTimeGetCurrent via gettimeofday, subtracting the 1970 to 2001
offset and adding microseconds. C05 BSD 116 requires the initial thread
and PL031 plus the architectural counter (runtime/start/README.md).
There is no monotonic or zero fallback. CoreFoundation NSDate.m supplies
NSDate and its class cluster. Foundation 4bca94dd src/NSDateFormatter.m
uses CFDateFormatter and ICU for templates and localized output. The guest
needs working clock, locale, calendar, time zone and ICU data. Verify
those with the shared SDK and signed guest before claiming runtime support.
Host tests do not execute Darwin Objective-C messaging.

Original Apache-2.0 sources and tests. Interface and behavior references
are swift-foundation 3b2296d9 Sources/FoundationEssentials/Date.swift and
Sources/FoundationInternationalization/Formatting/Date/DateFormatStyle.swift
(Apache-2.0 with Swift Runtime Library Exception), pinned Darling headers
and sources above (see CREDITS.md and component notices), and MIT Ghostty
83fb9562 QuickTerminalScreenStateCache, PermissionRequest and update views.
No upstream code, SDK files or executables are included.
