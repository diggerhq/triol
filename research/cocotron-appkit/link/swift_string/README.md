# Swift strings for the shared Foundation image

## Integration

Use the existing #857 build with #862 and the shared-header revision of
#867 when notifications are included. Keep its independent URL include
configuration and add the following arguments. LINK is the absolute
research/cocotron-appkit/link directory. OUT holds the shared Foundation
and Foundation.swiftmodule.

```sh
--include "$LINK/swift_string/shared" \
--locale --include "$LINK/swift_url" --source "$LINK/swift_url/URL.swift" \
--include "$LINK/swift_string" --source "$LINK/swift_string/String.swift" \
--data "$SWIFT_FOUNDATION" --source "$LINK/swift_string/StringData.swift"
```

The shared include directory selects one NSString declaration from
TirolURLInterop for String, notifications and UTType. Use these same include
paths for the Swift clients and ordinal 40 overlay. Start a fresh module
cache for each profile. Clang can reuse a previously compiled module after
include search paths change. Standalone builds omit the shared directory.

Test with LLVM Clang and the #862 and #867 sources present:

```sh
python3 -I "$LINK/swift_string/check_interop.py" --url "$LINK/swift_url" \
    --notifications "$LINK/swift_foundation/notifications/interop"
```

The check uses a temporary declaration-only NSObject header. It imports
each standalone module, checks that each shared consumer rejects a missing
URL dependency and imports the combined modules in both orders.

Supply each argument once. If the pinned Data sources are absent, omit
both --data and StringData.swift. That leaves one of 26 names unresolved.
The shared build owns localization. The two CharacterView conversions
belong to #869 and are excluded from the count.

Use the same target and SDK options for `Consumer.swift` with a different
module name, `-parse-as-library`, and these downstream include paths.
Include any other Clang dependencies enabled by the shared build.

```bash
imports=(-I "$OUT" -I "$LINK/swift_string/shared" -I "$LINK/swift_url" -I "$LINK/swift_string"
         -I "$LINK/swift_foundation/locale" -I "$LINK/swift_data/darwin"
         -I "$LINK/swift_data/bridge")
```

## UniformTypeIdentifiers at ordinal 40

Use the existing UTI build flags in `uti/check.py`. That standalone check
expects one missing export, so run the following combined variant in a
fresh directory instead. ROOT is the existing guest root, CACHE is the L15
cache, RUNTIME is the concurrency output and WORK is an empty scratch path.
Use the same Foundation module and image for the overlay and the app.

```bash
set -eu
cat "$LINK/uti/UTType.swift" "$LINK/swift_url/ContentType.swift" > "$WORK/UTType.swift"
export LD_LIBRARY_PATH="$CACHE/hostlibs"
swift=("$CACHE/tc/usr/bin/swiftc" -frontend -target arm64-apple-macosx27.0
       -sdk "$RUNTIME/sysroot" -resource-dir "$RUNTIME/res"
       -Xcc "-fmodule-map-file=$RUNTIME/res/shims/module.modulemap"
       -disable-readonly-static-objects -module-cache-path "$WORK/cache"
       -disable-implicit-string-processing-module-import -parse-as-library
       -enable-library-evolution -O "${imports[@]}" -I "$LINK/uti")
"${swift[@]}" -module-name UniformTypeIdentifiers -emit-module "$WORK/UTType.swift" \
    -o "$WORK/UniformTypeIdentifiers.swiftmodule"
"${swift[@]}" -module-name UniformTypeIdentifiers -emit-object "$WORK/UTType.swift" \
    -o "$WORK/UTType.o"
ld64.lld -arch arm64 -platform_version macos 27 27 -syslibroot "$ROOT" -Z \
    -ignore_auto_link -no_uuid -fixup_chains -adhoc_codesign -undefined error \
    -dylib -install_name /usr/lib/swift/libswiftUniformTypeIdentifiers.dylib \
    -compatibility_version 1 -current_version 1 "$WORK/UTType.o" \
    "$ROOT/System/Library/Frameworks/UniformTypeIdentifiers.framework/Versions/A/UniformTypeIdentifiers" \
    "$ROOT/usr/lib/libobjc.A.dylib" "$OUT/Foundation" \
    "$RUNTIME/install/lib/swift/libswiftCore.dylib" "$ROOT/usr/lib/libSystem.B.dylib" \
    -o "$WORK/libswiftUniformTypeIdentifiers.dylib"
python3 -I "$LINK/swift_string/check.py" --foundation "$OUT/Foundation.o" --overlay "$WORK/UTType.o"
python3 -I "$LINK/swift_url/abi.py" "$OUT/Foundation.o" --overlay "$WORK/UTType.o"
```

The extension reads the actual stored UTType object. Database availability
is still a runtime dependency. Object definitions alone do not prove final
exports or ordinals. No secondary Foundation image is built here.

## Scope and evidence

Darling Foundation 4bca94dd implements NSString creation and formatting in
src/NSString.m (NSPlaceholderString lines 473–538), comparisons and range
searches around lines 1178–1290, splitting and trimming around 1438–1540,
and replacement at 1944. Swift copies UTF-16 code units with explicit
lengths so embedded NUL survives. NSRange conversion checks the bounds
before indexing, including NSNotFound. Only UTF-8 is exposed. Formatting
uses withVaList and the existing provider, with its format support.

Run `python3 -I check.py` on Linux. The shared algorithms exercise real
swift-corelibs NSString calls through Host.swift. Linux supplies Encoding
and the standard Objective-C bridge. Consumer.swift exercises the native
bridge, literal initializer and range overload in a separate module.

Swift 6.0.3 compile-only checks with the Clang Objective-C importer covered
25 compiler names alongside #857 localization and Locale plus #862 URLs.
The remaining initializer was compiled as a primary file using the
swift-6.0.3-RELEASE Data declarations. This compiler cannot parse all
swift-6.4.4-RELEASE sources or #869's SendableMetatype. The UTI object
check used the Linux pointer and BOOL adaptations described in #862.
The shared ARM64 build and guest execution require independent verification.
