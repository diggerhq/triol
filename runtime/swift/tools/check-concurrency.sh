#!/usr/bin/env bash
# Host-only. Compile an async client using the installed Darwin modules.
set -euo pipefail
if (( $# != 2 )); then echo "usage: $0 L15_WORK OUT" >&2; exit 2; fi
here=$(cd "$(dirname "$0")/.." && pwd)
cache=$(cd "$1" && pwd -P)
export LD_LIBRARY_PATH=$cache/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
cd "$2"
sw=$PWD/install/lib/swift
lib=$sw/libswift_Concurrency.dylib
test -s "$sw/_Concurrency.swiftmodule/arm64-apple-macos.swiftmodule"
llvm-objdump --macho --dylib-id "$lib" | grep -Fx /usr/lib/swift/libswift_Concurrency.dylib
llvm-objdump --macho --dylibs-used "$lib" | grep -F '/usr/lib/system/libdispatch.dylib ('
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$cache/tc/usr/bin/swiftc" -target arm64-apple-macosx27.0 -sdk sysroot -resource-dir res \
  -Xcc -fmodule-map-file=res/shims/module.modulemap -module-cache-path "$tmp/cache" \
  -Xfrontend -disable-implicit-string-processing-module-import -parse-as-library -O \
  -emit-object "$here/tests/cli/concurrency.swift" -o "$tmp/async.o"
link_client() {
  ld64.lld -arch arm64 -platform_version macos 27 27 -syslibroot "$PWD/sysroot" \
    -Z -ignore_auto_link -dylib -install_name /usr/lib/async-check.dylib -no_uuid \
    -fixup_chains -adhoc_codesign -undefined error -o "$tmp/async.dylib" \
    "$tmp/async.o" "$sw/libswiftCore.dylib" "$PWD/sysroot/usr/lib/libSystem.B.dylib" "$@"
}
if link_client >"$tmp/missing.log" 2>&1; then
  echo "unexpected link without libswift_Concurrency" >&2
  exit 1
fi
grep -Fq 'undefined symbol: _swift_task_alloc' "$tmp/missing.log"
link_client "$lib"
llvm-nm -um "$tmp/async.dylib" | grep -F '_swift_task_alloc (from libswift_Concurrency)'
echo 'PASS native Swift concurrency module, dispatch dependency and strict client link'
