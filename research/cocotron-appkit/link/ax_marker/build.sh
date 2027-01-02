#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
here=$(cd "$(dirname "$0")" && pwd)
darling=$(realpath "$1")
sdk=$(realpath "$2")
mkdir "$3"
cd "$3"
src=$darling/src/frameworks/ApplicationServices/HIServices
headers=$darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk
(cd "$src" && sha256sum -c <<'PINS'
6e316565ec0b0a4aa0f85475862b40b4dbdd973b401ab630159f541998052617  src/AXTextMarker.c
c66552c3ce6c10cd6ca46e27fba696743db1fb75dff5e014e24971014bc7764a  include/HIServices/AXTextMarker.h
f88c3007eb0ffcfd72bd3a7481d83b3d23211c74065cf5869776a74ab9e720ad  include/HIServices/AXError.h
PINS
)
# End at AXTextMarkerRangeCopyEndMarker, before client and thread policy.
head -n 146 "$src/src/AXTextMarker.c" >markers.c
compile() {
    clang -target arm64-apple-macos14.0 -O2 -isysroot "$headers" -I"$src/include" -c "$1" -o "$2"
}
link_arm64() {
    ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$sdk" \
        -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
        --error-limit=0 "$@" "$sdk/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation" \
        "$sdk/usr/lib/libSystem.B.dylib"
}
compile markers.c markers.o
compile "$here/client.c" client.o
link_arm64 -dylib -install_name /usr/lib/libTirolAXMarkers.dylib markers.o -o libTirolAXMarkers.dylib
llvm-nm -gjU libTirolAXMarkers.dylib | LC_ALL=C sort >exports
diff -u "$here/exports.txt" exports
if link_arm64 -pagezero_size 0x4000 client.o -o omitted >omitted.log 2>&1; then exit 1; fi
sed -n 's/^.*undefined symbol: //p' omitted.log | LC_ALL=C sort -u >missing
diff -u exports missing
link_arm64 -pagezero_size 0x4000 client.o libTirolAXMarkers.dylib -o client
sha256sum libTirolAXMarkers.dylib client
