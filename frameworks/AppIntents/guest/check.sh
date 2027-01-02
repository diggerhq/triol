#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$here/build.sh" "$tmp"
getter='_$s10AppIntents0A6IntentPAAE04openA7WhenRunSbvgZ'
test "$(llvm-nm -gjU "$tmp/AppIntents")" = "$getter"
grep -F "$getter" "$root/research/v2-demand/matrix.tsv" | grep -q ghostty
swiftc -frontend -parse-stdlib -parse-as-library -module-name Client \
    -target arm64-apple-macosx14.0 -O -emit-object "$here/tests/Client.swift" -o "$tmp/Client.o"
clang --target=arm64-apple-macos14 -O2 -fno-stack-protector -ffreestanding \
    -c "$here/tests/main.c" -o "$tmp/main.o"
"$here/build.sh" "$tmp/core" --swift-core
projection='_$s10AppIntents15IntentParameterC14projectedValueACyxGvg'
test "$(llvm-nm -gjU "$tmp/core/AppIntents")" = "$(printf '%s\n' "$getter" "$projection")"
test "$(llvm-nm -ju "$tmp/core/AppIntents")" = '_swift_retain'
grep -F "$projection" "$root/research/v2-demand/matrix.tsv" | grep -q ghostty
for file in projection retain; do
    clang --target=arm64-apple-macos14 -O2 -fno-stack-protector -ffreestanding \
        -c "$here/tests/$file.c" -o "$tmp/$file.o"
done
cd "$root/runtime/start"
cargo build --locked --quiet --bin tstart --target-dir target
for part in fixtures guest harness; do
    sh "$part/build.sh" "$tmp"
done
python3 -I "$here/tests/run.py" "$tmp"
