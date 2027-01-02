# Native Swift UTType subset

From this directory, use the L15 cache, the intact output of #684, an
absolute guest path tree with strict signed L04 providers, the SHA-pinned
Ghostty 1.4.0 ARM64 slice and a fresh output path. Requires Python 3,
llvm-nm, llvm-objdump and ld64.lld.

```sh
python3 -IB check.py "$L15_CACHE" "$CONCURRENCY_OUT" "$GUEST_ROOT" "$THIN" /tmp/uti
```

The host check builds a resilient Swift module, libswiftUniformTypeIdentifiers.dylib
and a separate probe. The probe binds 17 of the 18 strong ordinal 40 names.
Foundation.URLResourceValues.contentType requires Swift Foundation. The
check verifies the provider method symbols, emitted selectors, class binds
and direct exports. Omitting the Objective-C UTType provider must fail.
It checks signature metadata only and installs nothing.

Interop.h contains original declarations for the public Objective-C ABI.
The value stores a strong reference. UTF-8 conversions use explicit lengths
and keep the source alive through the copy. Built-ins use the provider's
exported-type factory once per identifier because its globals are hidden.
The pinned Darling 2e20fd3d UTType.m factory creates declared types but
ignores the supplied parent. Identifier and tag queries retain their
provider failure behavior. This is a partial overlay, with no claim of
complete Swift conformance or binary compatibility.

## Signed probe

Use the signed C05 L04 closure with the probe as main, the overlay at
/usr/lib/swift/libswiftUniformTypeIdentifiers.dylib and the matching L15
/usr/lib/swift/libswiftCore.dylib. The measured layouts used main slides
0x100000000 and 0x723400000, Core slides 0x3d0000000 and 0xa80008000,
and overlay slides 0x3d4000000 and 0xa84008000. Both ran in QEMU after
tstart --aliases --verify-signatures --large-store. No diagnostic libraries.

Success is 37. Codes 41–43 identify built-in, export/bridge and invalid
identifier failures. Other failures return 64 plus a bit mask for lookup
(1), conformance (2), extension (4), preferred MIME (8) and MIME lookup
(16). Both layouts returned **95**. All basic checks passed, but all five
database checks failed. LaunchServices logged SQLite error 14 opening
/private/var/db/launchservices.db. Database-backed behavior remains blocked.
