# Ghostty Foundation.UUID

Compile **UUID.swift only** with the shared Foundation Swift sources, module
name Foundation and library evolution enabled. Include its public exports
when linking the framework. The implementation uses the Swift standard
library, including SystemRandomNumberGenerator (check swift_stdlib_random
and guest entropy). It adds no C module, Objective-C bridge, AppIntents
conformance, SDK or build changes. Keep a single UUID definition.

Original Apache-2.0 implementation and tests. The interface reference is
[swift-foundation UUID.swift](https://github.com/swiftlang/swift-foundation/blob/3b2296d9ed86ccc4e653fe8190de568d75c94b47/Sources/FoundationEssentials/UUID.swift)
(Apache-2.0 with Swift Runtime Library Exception), the revision used by
../swift_data. Its object imports three _foundation_uuid_* C helpers even
with NO_CSHIMS. Here Swift emits the tuple getter, shared String initializer,
resilient metadata and protocol conformances directly. Byte order and v4
bits follow RFC 9562 sections 4 and 5.4. No upstream source is vendored.

Run on Linux with Swift 6.4.2, GNU nm and Python 3.12.

    python3 -B check.py

The matrix selects 12 Foundation imports and excludes the separately owned
AppIntents witness. The test compares ELF spellings after removing one Mach-O
underscore, checks all 12 on both sides of a separate client link and requires
all 12 to fail without the provider. The client uses FoundationEssentials
as an independent reference for bytes, formatting, hash and JSON. It checks
malformed inputs, decoder error paths, version, variant and round trips.
This is host evidence only.

To check the existing shared build without rebuilding anything, run

    python3 -B check.py GHOSTTY_THIN FOUNDATION

Supply the pinned arm64 slice and the linked Foundation framework image.
This checks ordinal 4 and direct exports only. Target execution, call ABI
and guest randomness require independent verification.
