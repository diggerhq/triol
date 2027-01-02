#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
headers=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
cd "$(dirname "$0")"
gcc -std=c11 -O2 -Wall -Wextra -Werror -DAX_HOST_TEST preferences.c test.c -o "$out/host"
"$out/host"
frameworks=$headers/System/Library/Frameworks
for unit in preferences client test; do
    clang -target arm64-apple-macos14 -isysroot "$headers" -fblocks -O2 -Wall -Werror \
        -iframework "$frameworks/ApplicationServices.framework/Frameworks" \
        -iframework "$frameworks/CoreServices.framework/Frameworks" \
        -c "$unit.c" -o "$out/$unit.o"
done
# An interface-only link control, never a guest framework.
cf=${3:-"$out/CF.tbd"}
if [[ $# == 2 ]]; then
    cat > "$cf" <<'TBD'
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: /System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation
exports:
  - targets: [ arm64-macos ]
    symbols: [ ___CFConstantStringClassReference, _CFNotificationCenterGetLocalCenter,
               _CFNotificationCenterPostNotification, _CFNotificationCenterAddObserver,
               _CFNotificationCenterRemoveObserver, _CFEqual ]
...
TBD
fi
link=(ld64.lld -arch arm64 -platform_version macos 14 27 -Z -ignore_auto_link
      -undefined error --error-limit=0 -fixup_chains -no_uuid -adhoc_codesign)
"${link[@]}" -dylib -install_name @rpath/AXPreferences.dylib \
    "$out/preferences.o" "$cf" -o "$out/AXPreferences.dylib"
# Exercise the private hook linkage in the same image as the observer.
"${link[@]}" "$out/test.o" "$out/preferences.o" "$cf" -o "$out/observer"
llvm-nm -gjU "$out/AXPreferences.dylib" | LC_ALL=C sort > "$out/actual"
diff -u exports.txt "$out/actual"
llvm-objdump --macho --reloc "$out/preferences.o" > "$out/relocations"
grep -A3 '(__DATA,__cfstring)' "$out/relocations" | grep -q '___CFConstantStringClassReference'
grep -A2 '(__DATA,__data)' "$out/relocations" | grep -q 'unnamed_cfstring'
if "${link[@]}" "$out/client.o" -o "$out/omitted" 2>"$out/omitted.log"; then
    exit 1
fi
[[ $(grep -c 'error:' "$out/omitted.log") == 4 ]]
sed -n 's/^ld64.lld: error: undefined symbol: //p' "$out/omitted.log" | LC_ALL=C sort > "$out/missing"
diff -u exports.txt "$out/missing"
"${link[@]}" "$out/client.o" "$out/AXPreferences.dylib" -o "$out/client"
