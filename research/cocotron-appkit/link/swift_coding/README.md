# Ghostty Foundation coding

The pinned Ghostty 1.4.0 ARM64 main imports seven strong Swift symbols from
Foundation at ordinal 4. DockTilePlugin imports three at ordinal 1.
`verify.py` checks both thin hashes, load commands, chained slots, weakness
and the Ghostty subset of the v2 demand matrix.

| Slots | API | Caller |
| --- | --- | --- |
| Main 410–412 | JSONEncoder metadata, initializing init, encode dispatch | UserDefaults+AppIcon.swift writes optional AppIcon for CustomGhosttyIcon2 |
| Main 594–595 | NSKeyedArchiver.encodeEncodable, NSKeyedUnarchiver.decodeDecodable | CodableBridge.swift stores a property list at value inside an archive carried as data |
| Main 596, 602 | NSKeyedUnarchiver.unarchivedObject(ofClass:from:), NSCoder.decodeObject(of:forKey:) | PermissionRequest.swift and TerminalRestorable.swift use typed roots and fields |
| Plugin 29–31 | JSONDecoder metadata, initializing init, decode dispatch | Dock tile reads AppIcon with try? |

The main calls init at 0x100057dd0 and encode at 0x100057e0c with a
pointer to an optional enum, metadata and witness table. Plugin 0x15c8
uses metadata size and alignment, then 0x15dc calls init and 0x1608
passes Data in x1/x2 and an indirect result in x8. Both use x21 for
errors. Open classes and library evolution generate dispatch thunks.
Consumer.swift checks the ten names and calling conventions independently.

## Reproduce

Run from research/cocotron-appkit/link at this revision. Use #862
175385ff's swift_url directory and swiftlang/swift-foundation at
3b2296d9ed86ccc4e653fe8190de568d75c94b47. MAIN and DOCK are the ARM64
slices of Contents/MacOS/ghostty and Contents/PlugIns/DockTilePlugin.plugin/Contents/MacOS/DockTilePlugin
from the pinned v2 Ghostty.app. Use integration/ghostty/probe.py's
macho.pick_arm64 on each extracted executable.

```sh
python3 -IB swift_coding/verify.py "$MAIN" "$DOCK" --repo "$SWIFT_FOUNDATION" --url "$URL_DIR"
```

Swift 6.4.2 on Linux uses the #866 storage in a test-only SwiftBytes
module, with system Foundation as a reference and for object serialization.
The ARM64 compile-only check uses the retargeted Swift interface and
declaration-only headers from #866, including a scratch NSObject declaration
for class checks. It emits one Foundation object and a separate client IR.

Append these options once to #857 4870420e's shared build, including
#866's options here only if absent. Use the TirolURLInterop configuration.

```sh
--data "$SWIFT_FOUNDATION" --source "$URL_DIR/URL.swift" --include "$URL_DIR" \
--include "$PWD/swift_data/files" --source "$PWD/swift_data/files/DataFiles.swift" \
--include "$PWD/swift_coding" --source "$PWD/swift_coding/Archive.swift" \
--source "$PWD/swift_coding/Encode.swift" --source "$PWD/swift_coding/Decode.swift" \
--source "$PWD/swift_coding/DarwinWire.swift"
```

Exclude Host.swift and tests. Check the scratch image without installing it.

```sh
python3 -IB swift_coding/verify.py "$MAIN" "$DOCK" --image "$OUT/Foundation"
```

## Evidence and limits

The Linux client compares JSON and binary plist in both directions with
Foundation. It covers optional icons, nested enum payloads, Unicode, NUL,
base64, signed limits, booleans and nulls. Invalid JSON, unknown cases,
bad base64, nonfinite floats and wrong types must fail. The nested secure
archive test checks binary data, strings, flags, integer bounds, a malformed
state and a graph made by the reference encoder.

The Linux reference alone loses distinctions when archiving false, integer
zero and the reserved plist null marker together. ArchiveControl.swift
reproduces this separately. The secure archive round trip excludes this
combination. The JSON and plist tests include it. Darwin runtime behavior
remains unverified, including class rejection, exceptions, NSNumber precision
and archive identity. The two typed wrappers use the existing class-filtered
selectors. The property list path uses decodePropertyListForKey: and its
class allowlist. There is no fallback to unrestricted decoding.

This slice implements default strategies for the observed payloads. It
limits nesting to 256 levels and integer output to signed or unsigned 64
bits. It does not implement custom strategies, specialized Date handling,
full NSError translation or byte-stable key order. No guest or app runs.

Original Apache-2.0 implementation. Interface and caller facts from the
in-tree inventory, Ghostty 83fb9562 (MIT), Swift 5.0 public Foundation
overlay NSCoder.swift and PlistEncoder.swift (Apache 2.0 with runtime
exception), and provider selectors from Darling Foundation 4bca94dd
(NSCoder, NSKeyedUnarchiver, NSJSONSerialization). No upstream code or
application binaries included.

## Shared Objective-C declarations

Coding.h imports #880 TirolStringInterop and #857 TirolErrorInterop when
their header directories are on the module search path. Keep those paths
on downstream clients. Without either module, coding supplies only the
missing class declarations. With #857's bridges enabled, import
TirolBridgeInterop for dictionary accessors and NSNumber factories.
Coding supplies their fallback declarations only when needed. The mutable
dictionary factory is always a coding category.

With the Objective-C headers rooted at `$HEADERS/objc/NSObject.h`, run
from the link directory with #862 175385ff, #880 42713a99, #857 a3804678
and #867 12781bd1 available. Use a new module cache when changing profiles.

```sh
python3 -IB swift_coding/check_interop.py --url "$URL_DIR" --string swift_string \
    --errors swift_foundation/errors --headers "$HEADERS" \
    --bridges swift_foundation/bridges --notifications swift_foundation/notifications/interop
```

Each ARM64 syntax check uses a fresh Clang module cache. The cases cover
standalone use, String and Error separately, both together and both orders
of the full profile. The last two options are optional for narrower profiles.
For the full SDK build keep swift_string/shared, swift_string,
swift_foundation/errors, swift_foundation/bridges and
swift_foundation/notifications/interop alongside the coding and URL include
paths on both the provider and its clients.

For a negative control, use the original Coding.h from dfb8f576 in a
separate directory with its module map in place of this coding directory.
Import String, Error, Bridge, Notification and then Coding and access the
array and dictionary methods. Clang diagnoses conflicting definitions for
NSArray (objectAtIndex: parameter name), NSDictionary and NSMutableDictionary.
Keep this control outside all include roots of the passing build.
