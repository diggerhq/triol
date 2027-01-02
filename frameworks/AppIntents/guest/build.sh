#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?provide an output directory}
mkdir -p "$out"
swiftc -frontend -parse-stdlib -parse-as-library -module-name AppIntents \
    -target arm64-apple-macosx14.0 -O -emit-object "$here/Default.swift" -o "$out/Default.o"
chains=-no_fixup_chains
extra=()
if [[ $# == 2 && $2 == --swift-core ]]; then
    chains=-fixup_chains
    clang --target=arm64-apple-macos14 -c "$here/Projection.s" -o "$out/Projection.o"
    extra=("$out/Projection.o" "$here/libswiftCore.tbd")
elif [[ $# == 2 && $2 == --identity ]]; then
    clang --target=arm64-apple-macos14 -c "$here/Identity.s" -o "$out/Identity.o"
    extra=("$out/Identity.o")
elif [[ $# != 1 ]]; then
    echo "usage: $0 OUT [--swift-core|--identity]" >&2
    exit 2
fi
ld64.lld -arch arm64 -platform_version macos 14 14 -no_uuid -no_function_starts \
    -no_data_in_code_info "$chains" -adhoc_codesign -dylib \
    -install_name /System/Library/Frameworks/AppIntents.framework/Versions/A/AppIntents \
    -compatibility_version 1.0 -current_version 1.0 -o "$out/AppIntents" "$out/Default.o" "${extra[@]}"
