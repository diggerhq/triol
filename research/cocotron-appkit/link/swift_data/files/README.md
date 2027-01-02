# Foundation.Data file operations

This extends the single Foundation module from #857. The existing
`--data` path supplies Data, __DataStorage, DATA_LEGACY_ABI and the copying
NSData bridge. No Swift value type is defined by this extension. The
TirolDataFiles Clang module supplies LP64 option sets and POSIX helpers.
Keep #862's Foundation underlying module as the only one of that name.

## SDK replay

From research/cocotron-appkit/link use absolute paths. URL_DIR is the
swift_url directory from #862. SWIFT_FOUNDATION is swiftlang/swift-foundation
at 3b2296d9ed86ccc4e653fe8190de568d75c94b47. From #857 at 4870420e, add these arguments once to the
[shared build](../../swift_foundation/README.md) in scratch

```sh
--data "$SWIFT_FOUNDATION" --source "$URL_DIR/URL.swift" --include "$URL_DIR" \
--include "$PWD/swift_data/files" --source "$PWD/swift_data/files/DataFiles.swift"
```

This selects #862's TirolURLInterop. If the combined build uses an
underlying Foundation module for NSURLResourceKey identity, use that
configuration instead of --include "$URL_DIR". Keep the Data flags the
same. Add the file module include path to downstream clients too. Do
not include tests/ or a second Data object in the SDK.

Check the resulting image without installing or executing it

```sh
python3 -IB swift_data/files/verify.py "$THIN" --image "$OUT/Foundation"
```

This checks the pinned ARM64 Ghostty main, ordinal 4, the demand matrix,
the Foundation install name and 21 direct export definitions. JSON coding,
String conversion and keyed unarchiving belong to separate API owners.

## ARM64 compile-only control

```sh
python3 -IB swift_data/files/arm.py "$THIN" "$SWIFT_FOUNDATION" "$URL_DIR"
```

With Swift 6.4.2 on Linux, compile Localization.swift, the #862 URL source,
the pinned --data inputs including the copying bridge and DataFiles.swift
as one resilient Foundation module. Check all 14 Data and seven storage
definitions against Ghostty and compile a separate consumer against the
emitted module. The diagnostic uses the open retargeted Swift interface,
declaration-only C headers and an unused AutoreleasingUnsafeMutablePointer
declaration. Swift 6.4.2 ASTContext::hasPointerArgumentIntrinsics requires
this declaration for Objective-C interop even when no autoreleasing pointer
is used. These test declarations are never SDK inputs. No object is linked
or run by this control.

## Linux controls

Use Swift 6.4.2, Python 3, GNU binutils and the same checkout and thin slice.

```sh
python3 -IB swift_data/files/verify.py "$THIN" --repo "$SWIFT_FOUNDATION" --url "$URL_DIR"
python3 -B swift_data/bridge_check.py "$SWIFT_FOUNDATION"
```

A separate Linux client links a resilient module containing the real
pinned storage, localization, DataFiles.swift and a test-only resilient
file location. That fixture isolates the ABI check from Linux Foundation's
competing storage conformances. 18 of 21 exported names match after adding
the Mach-O underscore. The remaining three are Objective-C bridges, tested
separately for copy isolation. The second run uses the actual #862 URL
source (175385ff) with its Linux NSURL adapter and isolated SwiftBytes.
Both runs exercise empty and multi-chunk files, slices, truncation,
exclusive creation, invalid options, nonlocal URLs and atomic replacement.
The #862 run also checks a path relative to a directory URL with spaces
and Unicode in the child name. Python checks the decoded filename. The
test fixture supplies otherwise invalid empty and embedded-NUL paths.
A 4096-byte file size limit forces a partial write then EFBIG. The parent
checks the original bytes independently and verifies no temporary remains.

## Calling convention and limits

The pinned Ghostty read at 0x10005a008 passes a URL address in x0 and zero
options in x1. Its success branch at 0x10005a14c consumes x0 and x1.
The write at 0x100126618 passes a URL address, 1 (atomic) and the Data words
in x0 through x3. Both check x21 for a thrown error. Independent Linux
client IR verifies the pointer, 64-bit flags, two-word Data and Swift
error convention. Data is frozen and URL must remain resilient. Darwin
linkage and guest syscall behavior require separate verification.

Only local files and default reads are supported. Writes allow default,
atomic or withoutOverwriting. Unsupported flags throw before opening.
Atomic writes use a private same-directory temporary and rename. There
is no crash-durability guarantee, preservation of existing metadata, or
NSError translation. The guest needs working open, read, write, close,
mkstemp, rename and unlink. No helper or guest is launched by these checks.

Original Apache-2.0 implementation. Interface facts from the in-tree
Ghostty inventory, the pinned executable and swift-foundation's
Data+Reading.swift and Data+Writing.swift (Apache 2.0 with Swift Runtime
Library Exception). No upstream code or binaries included.
