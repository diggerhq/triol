# Swift Data host check

## Native ARM64 link

Use the pinned swift-foundation repository below, the L15 cache and complete
concurrency output from #684, the signed guest library root and the pinned
Ghostty 1.4.0 ARM64 slice. Use a fresh scratch path. Requires Python 3, Git,
ld64.lld and llvm-objdump.

```sh
python3 -IB native.py "$SWIFT_FOUNDATION" "$L15_CACHE" "$CONCURRENCY_OUT" \
    "$GUEST_ROOT" "$THIN" /tmp/data-arm64
```

This compiles the same storage sources and page helpers with Swift 6.4.4 for
ARM64 macOS 27. The Darwin Clang module exposes L15 sysroot headers. Its
small local header declares the missing VM call and reads mach_task_self_
through the sysroot macro. NO_TYPED_MALLOC and NO_CSHIMS select ordinary
Darwin allocation and DATA_LEGACY_ABI selects the imported representation.
Expect FoundationPreview, nullability and unavailable _SwiftifyImport
macro warnings.

The host check strictly links @rpath/DataSubset.dylib and a separate ARM64
client, rejects a link without libSystem and checks direct exports against
Ghostty. The reference run covered 9 of 14 Data names. All 307 imports use
positive ordinals (284 SwiftCore, 6 libobjc, 17 libSystem). Three NSData
bridges and two URL operations remain outside this subset. The temporary
module uses the Foundation name for Swift mangling. The dylib cannot supply
Ghostty's Foundation framework at ordinal 4. The check never executes the
Darwin client, installs a module or stages an image.

## Linux control

CoreTransferable needs Swift Foundation.Data for its asynchronous closures.
Use a scratch checkout of https://github.com/swiftlang/swift-foundation.git
at swift-6.4.4-RELEASE (Apache 2.0 with Swift Runtime Library Exception).
From this directory on Linux with Swift 6.4.2 and GNU binutils run

    python3 check.py /path/to/swift-foundation /path/to/ghostty-arm64-thin

The checker extracts the pinned Git objects into temporary storage. It builds
only the byte collection and storage files, with local page helpers and no
Foundation C shims. Swift 6.4.2 warns about FoundationPreview availability.
The default Linux build lacks the enum metadata imported by Ghostty.
The Apple platform setting DATA_LEGACY_ABI from upstream Package.swift
restores it. A separate client loads only the scratch Foundation library
and exercises the 16-byte layout, slicing, growth and copy-on-write.

Nine of fourteen direct Data names match after accounting for the Mach-O
underscore. Three NSData bridges and two URL file operations remain absent.
ELF spelling and host behavior do not establish Darwin ABI compatibility.
No framework is installed or staged.

## Copying NSData bridge

Run `python3 -B bridge_check.py /path/to/swift-foundation` on Linux.
The script compiles the same pinned storage as SwiftBytes to avoid colliding
with host Foundation. It compiles the extension in a separate client against
the real Linux NSData and NSMutableData. The compiler warns about retroactive
conformance in this test arrangement. The client mutates each side after
conversion and checks the copy stayed unchanged. It also checks nil, empty,
nonzero slice offsets, embedded zeros and sizes on both sides of inline storage.

For the native build, include bridge/Bridge.swift directly in the Swift
Foundation module with -I pointing at bridge/. The local Clang declarations
describe the public NSObject and NSData interface used by the copying paths.
No borrowed buffer escapes either call. The Linux test does not verify
Objective-C dispatch, Darwin symbol names or the guest provider.
