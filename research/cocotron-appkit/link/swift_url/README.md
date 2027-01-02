# Swift URL sources for the existing Foundation image

Use #857's shared build. From `research/cocotron-appkit/link`, add these
arguments to its normal Foundation command.

```sh
--source "$PWD/swift_url/URL.swift" --include "$PWD/swift_url"
```

Keep the existing `-module-name Foundation -enable-library-evolution`,
Objective-C interop and Foundation link. Do not install a second Foundation
library. No added dylibs or underlying-module flag are needed. The Clang
module is named TirolURLInterop. Compile downstream clients, including
`Consumer.swift`, with `-I "$OUT" -I "$PWD/swift_url"` plus the search
paths of other enabled overlays. The ordinary Darwin build does not
define TIROL_URL_HOST.

## Providers

Darling Foundation 4bca94dd supplies NSURL and NSURLComponents. The Swift
values retain an immutable URL or copy the component path. Equality and
hashing use the retained object's methods. Shared arguments on the older
initializers match the swift-foundation 3b2296d9 declarations. The imported
NSString key wrapper derives its Hashable conformance from NSString.
Adding the conformance directly to NSURLResourceKey in a separate module
changes the generated resourceValues(forKeys:) name.

Darling CoreFoundation d11dc471 NSURL.m implements getResourceValue:forKey:error:
and the requested file flags. It tests the owner execute bit for isExecutable.
Only requested keys are read. Missing optional values remain nil and a
failed read throws a Swift error without carrying the original NSError.
The overlay keeps the returned content type object alive. Its availability
depends on the underlying type database. Other keys have no typed getters.
String parsing uses NSURLComponents and NSURL. It does not implement every
modern invalid-character repair or general URLComponents editing API.

## Separate ordinal 40 overlay

In a fresh scratch directory concatenate `uti/UTType.swift` followed by
`swift_url/ContentType.swift` as one Swift file. Compile that file in place
of UTType.swift with the existing UniformTypeIdentifiers overlay settings
plus the Foundation client search paths above. Link the combined Foundation
image as well. Same-file access lets the initializer retain the actual
TirolUTInterop.UTType instance without a second lookup. Never add
ContentType.swift to Foundation. The extension has its own provider.

## Checks

Run `sh check.sh` here on Linux. The client tests independent URL values,
bridges, components, malformed input, Unicode, path resolution and real file
permissions. Host.swift adapts swift-corelibs APIs, including its Swift URL
symlink resolver. This is a behavior control, not Darwin execution.

Use `python3 -I abi.py /path/to/Foundation.o --overlay /path/to/overlay.o`
to compare external definitions with Ghostty's 41 Foundation names in the
repository matrix and check the additional UniformTypeIdentifiers getter.
Omit --overlay to check Foundation alone. This checks compiler output only.
Use the shared SDK replay for actual export, ordinal and runtime checks.

Local Swift 6.0.3 Linux tests used the Objective-C importer with Darwin
headers for a separate compile-only check. URL.swift and #857 Localization.swift
together emitted all 41 definitions. Consumer.swift compiled against that
module and refused a missing TirolURLInterop. For the separate getter check,
the existing UTI source needed host-only adaptations to its raw pointer
conversions and signed-char BOOL. Those changes are unnecessary for the
original Darwin build. No ARM64 execution or SDK installation is implied.
