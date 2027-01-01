#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?provide an output directory}
mkdir -p "$out"
swiftc -frontend -parse-stdlib -parse-as-library -module-name AppIntents \
    -target arm64-apple-macosx14.0 -O -emit-object "$here/Default.swift" -o "$out/Default.o"
ld64.lld -arch arm64 -platform_version macos 14 14 -no_uuid -no_function_starts \
    -no_data_in_code_info -no_fixup_chains -adhoc_codesign -dylib \
    -install_name /System/Library/Frameworks/AppIntents.framework/Versions/A/AppIntents \
    -compatibility_version 1.0 -current_version 1.0 -o "$out/AppIntents" "$out/Default.o"
