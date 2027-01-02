# Ghostty Measurement overlay

Append to the single #857 Foundation build. Enable --locale once for
Ghostty's locale bridge and retain #863's DurationUnits.swift if selected.
M points here. The shared image needs its existing NSMeasurement, NSUnit,
NSUnitDuration, NSMeasurementFormatter, NSNumberFormatter and ICU providers.

    --source "$M/Measurement.swift" --include "$M/interop"

Pass -I "$M/interop" and the other selected Clang module paths to consumers
of Foundation.swiftmodule. With #864 enabled the header reuses its NSFormatter
declaration. No extra library or Objective-C implementation is added.
Do not include Host.swift, diagnostic/, or TIROL_MEASUREMENT_HOST in the SDK.

## Verification

Use the pinned thin arm64 executable from integration/ghostty and an existing
#857 source directory F (4870420e). D is #863's DurationUnits.swift at
c856e249, DATE is #864's swift_date directory at aa98baf2 (optional).
DF is the darling-foundation 4bca94dd checkout. ICU_LIB contains libicui18n
and libicuuc with the Apple measure APIs enabled. Tested on Linux with Swift
6.4.2 including _foundation_unicode headers, ICU 76142.4.7, Clang/LLVM 21.1.8
and Python 3.12. The second command only inspects the existing SDK link.

    python3 -B check.py "$THIN" --foundation "$F" --duration "$D" --date "$DATE" \
        --darling "$DF" --icu "$ICU_LIB"
    python3 -B check.py "$THIN" --linked "$OUT/Foundation"

The diagnostic uses ../swift_interface.py, an isolated module cache and
a declaration-only NSObject. The base localization, Locale, Duration and
optional Date definitions must all survive. The overlay adds the three
missing Swift names. The independent ARM64 client imports all five names.
To exercise it in a signed guest, compile Consumer.swift separately with
-parse-as-library -D MEASUREMENT_GUEST_TEST and the SDK's client flags.
Expect Measurement boundary passed after three en_US comparisons.
Guest execution and the real Objective-C formatter path remain unverified.

The Linux client checks copy isolation, fractional and negative quantities,
milliseconds and a length conversion against swift-corelibs Foundation.
Omitting the module library must fail to link. Linux lacks MeasurementFormatter,
so a test-only observer checks the actual boxed NSMeasurement and a returned
UTF-8 buffer with an embedded zero. A separate C probe uses the pinned
Darling unit rules and real host ICU. It checks conversion of meters to
kilometers as a control and verifies that duration stays in milliseconds,
including 1,001 ms. Expect Linux library evolution warnings.

## ABI and limits

The matrix agrees with five strong Foundation ordinal 4 entries. Slots 413,
414 and 601 are the generic initializer, nominal descriptor and formatter
extension. Slots 2683 and 2684 are existing Objective-C classes. #863 owns
Duration.UnitsFormatStyle.Unit and FormatStyle. Neither is a measurement unit.

In the unchanged Ghostty slice, 0x1001348d8 gets milliseconds. At 0x100134904
the initializer receives the result address in x8, Double in d0, unit in x0
and metadata in x1. The caller selects providedUnit (1) up to 1,000 and
naturalScale (2) above it, then sets en_US. At 0x1001349b4 the extension
takes an indirect measurement in x0, unit metadata in x1 and self in x20.
It returns the two String words. The compiler generates these entry points.

Darling NSMeasurementFormatter.m's dimensionOfUnit excludes duration.
NSMeasurementFormatterRules.h has no duration scale ladder. The bridge
delegates to the configured formatter and copies its NSString with explicit
UTF-8 length. A nil formatter result or invalid buffer traps. No additional
scaling, generic arithmetic, conversion API or coding conformance is claimed.

Original Apache-2.0 code. Interface and behavior facts from MIT Ghostty
83fb9562 Ghostty.ChildExitedMessage.swift, Darling Foundation 4bca94dd
NSMeasurement, NSUnit, NSUnitDimensions and NSMeasurementFormatter sources
and headers (Darling GPL-3.0, individual notices apply), and Swift Foundation
public Measurement API. No upstream sources or SDK artifacts included.
