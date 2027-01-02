# Localized resources in the existing Foundation

Run on Linux with Swift 6.4.2, LLVM 21 and the pinned Ghostty 1.4.0 arm64 slice.

    python3 -IB check.py --thin "$THIN"

This runs a separate Linux client against a resilient test module, then uses
the retargeted open Swift interface for object-only ARM64 diagnostics. Neither
the test library nor the diagnostic object belongs in a guest.

## Shared SDK build

Use the L15 Swift 6.4.4 cache, #684 concurrency output and completed Darling
build. SRC contains darling/. Use a fresh output path, Ninja, unwrapped Clang
19.1.7 and llvm-objdump. Start with localization alone.

    python3 -IB build.py "$CACHE" "$RUNTIME" "$T/build" "$SRC" "$OUT" \
        --clang "$CLANG" --thin "$THIN"

Add each optional Swift unit with `--source /absolute/path/URL.swift` or
`--source /absolute/path/UUID.swift`. Repeat `--include DIR` for Clang modules
and `--library PATH` for extra link inputs. Use unique Swift basenames and no
self-import. Optional `--data "$SWIFT_FOUNDATION"` includes the pinned
swift_data sources and NSData bridge from the same repository checkout
as the swift_data test. Do not add a separately compiled Foundation object.

All units go into both frontend invocations with one module name, Foundation,
and library evolution enabled. Use OUT/Foundation.swiftmodule via -I OUT for
AppIntents clients with the same Swift toolchain, target, sysroot, resource
directory and required Clang search paths. OUT/Foundation is the signed
scratch result of the 280-object link with the Swift object and real L15
core appended. The recipe checks the install name, dependencies, all 2,402
original exports including reexports and ten new direct definitions. It
does not install anything or regenerate the installed interface. Verify
guest closure and execution separately.

## Evidence and limits

Ghostty commit 83fb95624b0439ee660c2679b43b38c8b63769cd uses resource
witnesses in Ghostty.Error and GhosttyIntentError, dynamic strings in
CommandEntity and a single String interpolation in TerminalEntity.
The pinned slice imports #122–123, #473–476 and #566–569 from ordinal 4.
The optional bridges unit below adds the weak NSUndoManager method #593.

At 0x100021f48 and 0x100021f7c the caller loads value witness tables for
the resource and interpolation, then reads each size at offset 0x40.
0x100021fb4 and 0x100022010 use indirect results in x8. The append calls
use x20 for self. The literal at 0x10001f144 also returns indirectly.
Storage is private to this implementation. No fixed Darwin layout is assumed.

The local resolve(using:) helper defers lookup, preserves literal strings
and accepts sequential %@ substitutions and %% escapes for interpolated
values. Unsupported translations return nil. No bundle lookup, automatic
locale selection, non-String interpolation or coding support is claimed.

Original Apache-2.0 Swift and Python. Public declaration facts from Apple
Developer documentation for Foundation.LocalizedStringResource,
CustomLocalizedStringResourceConvertible and Swift.String.LocalizationValue.
Import and call facts from the in-tree corpus pin and MIT Ghostty sources.
No SDK or upstream source is included.

## Optional UUID and Locale

Use #855 at 170c532a for UUID.swift and its adjacent Client.swift.
To test the units together, set INCLUDE to the Darling I02 usr/include
directory with its Objective-C headers. The diagnostic omits the duplicate
Dispatch module map. The real SDK recipe uses L15's sysroot instead.

    python3 -IB check.py --thin "$THIN" --uuid ../swift_uuid/UUID.swift \
        --locale-headers "$INCLUDE"

Add `--source ../swift_uuid/UUID.swift --locale` to the shared build command
to check all 26 imports. Omit --locale for the 22 pure Swift names. When
using --locale, also give downstream compilers `-I "$PWD/locale"` so they
can find TirolLocaleInterop. No AppIntents witness is supplied here.

Ghostty.ChildExitedMessage passes en_US to Locale at 0x100134940 with
the result in memory at x8. At 0x100134944 the bridge receives self in
x20 and returns an NSLocale in x0 for setLocale:. The bridge creates an
NSString using UTF-8 bytes and their exact length, then calls the existing
NSLocale initializer backed by CFLocaleCreate. Selector facts come from
Darling CoreFoundation NSLocale.m and Foundation NSString declarations.
This subset stores explicit identifiers only. It does not implement
canonicalization, locale discovery or general Objective-C conversion.
The Linux reference test uses a separately named module and calls the
host NSLocale initializer. It cannot test Darwin selector dispatch.

## URL module ownership

For #862 at 175385ff, add these arguments to the shared build from this
directory. This uses the separate TirolURLInterop Clang module.

    --source ../swift_uuid/UUID.swift --source ../swift_url/URL.swift --include ../swift_url

Pass `-I "$OUT" -I ../swift_url` to each downstream Swift compilation.
With --locale add `-I locale` downstream as well. Locale reuses the URL
unit's NSString declaration, avoiding duplicate Objective-C class imports.

To attribute the Clang types to Foundation instead, replace the URL
--include argument with `--underlying-module ../swift_url/underlying`.
This supplies -I DIR and -import-underlying-module to both Foundation
frontend actions. Give clients `-I "$OUT" -I ../swift_url/underlying`
and the optional Locale include. Keep the two URL module paths mutually
exclusive. Only the provider imports the underlying module explicitly.
No underlying module is selected by default.

    python3 -IB check.py --thin "$THIN" --uuid ../swift_uuid/UUID.swift \
        --url ../swift_url --locale-headers "$INCLUDE"

This checks both module arrangements with and without Locale. It verifies
all 41 strong URL definitions alongside localization and UUID (63 total,
67 with Locale), then compiles #862's independent Consumer.swift against
each emitted module and checks its exact resourceValues(forKeys:) import.
The diagnostic uses the open retargeted Swift interface. Run the SDK
recipe separately to verify the linked exports and downstream users.

## Error conversion and combined build

Use `--errors` for Ghostty's 12 strong error imports. Clients need
`-I errors -I locale` alongside the emitted Swift module. Locale's
standalone NSString declaration is shared even when Locale.swift is
disabled. The underlying URL configuration and TirolURLInterop supply
their own NSString as in the Locale build.

    python3 -IB errors/check.py --thin "$THIN" --headers "$INCLUDE"

The Linux module uses the host NSError initializer and selectors. The
independent ARM64 client references slots 196–201, 435–437, 471–472 and
621. The diagnostic checks those exact symbols and the direct reference
to the existing NSError class. It does not execute Objective-C in a guest.

The conversion subset covers explicit Swift Error domain and code,
dictionary userInfo and four LocalizedError properties. The Darwin adapter
copies these into the existing NSError initializer. Its localizedDescription
selector handles fallback. An incoming NSError is retained in a Swift Error
value so the reverse conversion returns the original object. The wrapper
assumes an immutable NSError as required for crossing concurrency boundaries.
A nil input yields a private error. This does not implement general dynamic
NSError casts, reconstruction of the original Swift type from NSError,
custom NSError subclasses with mutable state or CocoaError domain mapping.

Original Apache-2.0 code. Interface facts from Ghostty 83fb9562
ScriptRecord.swift, the pinned executable, Swift 92e53ed5 ErrorType.swift
and ErrorObject.mm, and Darling CoreFoundation NSError.m. No private
Swift or NSError layout is accessed.

For a combined replay, run from the link directory with #855, #862, #863,
#864, #866, #869 and #870 present. Use the existing build inputs above.

    python3 -IB swift_foundation/build.py "$CACHE" "$RUNTIME" "$T/build" "$SRC" "$OUT" \
        --clang "$CLANG" --thin "$THIN" --locale --errors --data "$SWIFT_FOUNDATION" \
        --source swift_uuid/UUID.swift --source swift_url/URL.swift --include swift_url \
        --source swift_foundation/duration/DurationUnits.swift \
        --source swift_date/Date.swift --include swift_date/interop \
        --source swift_data/files/DataFiles.swift --include swift_data/files \
        --include swift_string --source swift_string/String.swift --source swift_string/StringData.swift \
        --source swift_attributed/AttributedString.swift --source swift_attributed/Markdown.swift

The combined export check expects 190 requested definitions, including
weak import 565. Keep all four explicit include directories on downstream
compiler commands plus `-I "$OUT" -I swift_foundation/errors -I swift_foundation/locale
-I swift_data/bridge -I swift_data/darwin`. Keep the diagnostic Swift
interface and #866's test headers out of the SDK.

## Collection, number and undo bridges

Append both flags to the combined command above, using the separate
TirolURLInterop configuration. Keep `-I swift_foundation/bridges` on
every downstream Swift command, including clients of unrelated APIs.

    --include swift_foundation/bridges --source swift_foundation/bridges/Bridges.swift

The combined check now expects 205 names. Slots 562–564 and 581–590 cover
Dictionary, Array, Bool, Set and Int. Slot 592 registers a typed undo
handler. Weak slot 593 resolves the default action name without a translation
catalog. The optional unit reuses String, URL and error Clang declarations.
Foundation copies the undo block and holds an unowned target. Callers must
unregister targets before deallocation. The collection bridges copy eagerly
and require Objective-C-compatible keys. They do not provide lazy storage.

Run from the link directory using #862 and #870 plus the pinned Objective-C
include tree used by the error check.

    python3 -IB swift_foundation/bridges/check.py --thin "$THIN" \
        --headers "$HEADERS" --string swift_string --url swift_url

Linux exercises numeric exactness, collections, failed casts, the typed
callback and action text using host Foundation adapters. The ARM64 diagnostic
compares the pinned import names against an independent client and provider,
then checks the omission case. Objective-C dispatch, block copying and
guest execution require SDK replay. Interface facts come from the pinned
Ghostty imports and darling-foundation 4bca94dd headers for NSArray,
NSDictionary, NSSet, NSNumber and NSUndoManager and its NSUndoManager.m.
All implementation and tests here are original.
