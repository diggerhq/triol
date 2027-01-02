#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
if [[ $# != 5 ]]; then
    echo "usage: $0 SWIFT_WORK STORE L04 ORIGINAL NEW_OUTPUT" >&2
    exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(realpath "$1")
store=$(realpath "$2")
l04=$(realpath "$3")
original=$(realpath "$4")
tbd=$(realpath "${LIBSYSTEM_TBD:-$work/sysroot/usr/lib/libSystem.tbd}")
mkdir "$5"
out=$(realpath "$5")
cd "$out"
unset C05_EXT2 C05_SERIAL_STDIN C05_SAMPLE_FILES C05_SINGLE_CHILD
export LD_LIBRARY_PATH="$work/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
tc=$work/tc/usr/bin
core=$work/install-core/lib/swift/libswiftCore.dylib
mkdir tool
ln -s "$tc/swiftc" tool/swiftc
PATH="$out/tool:$PATH" bash "$root/frameworks/AppIntents/guest/build.sh" "$out/provider" --swift-core
"$tc/swiftc" -parse-as-library -target arm64-apple-macosx27.0 -sdk "$work/sysroot" \
    -resource-dir "$work/res" -Xcc "-fmodule-map-file=$work/res/shims/module.modulemap" \
    -module-cache-path "$out/cache" -Xfrontend -disable-implicit-concurrency-module-import \
    -Xfrontend -disable-implicit-string-processing-module-import -O -module-name ProjectionClient \
    -c "$here/Client.swift" -o Client.o
"$tc/clang" --target=arm64-apple-macos27 -c "$here/caller.s" -o caller.o
ld64.lld -arch arm64 -platform_version macos 27.0 27.0 -Z -ignore_auto_link \
    -no_uuid -adhoc_codesign -no_function_starts -no_data_in_code_info \
    -pagezero_size 0x4000 -fixup_chains Client.o caller.o provider/AppIntents "$core" \
    "$store/usr/lib/libobjc.A.dylib" "$tbd" -o client
sha256sum client provider/AppIntents "$core" "$l04" "$original"
for tool in plan start; do
    cargo build --locked --manifest-path "$root/runtime/$tool/Cargo.toml" \
        --target-dir "$out/host" --bin "t$tool"
done
sh "$root/runtime/start/guest/build.sh" "$out"
sh "$root/runtime/start/harness/build.sh" "$out"
python3 -IB "$here/replay.py" "$store" "$core" "$l04" "$original"
