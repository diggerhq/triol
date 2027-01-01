#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustc --edition=2021 --crate-type lib lib.rs --out-dir "$out"
rustc --edition=2021 --test lib.rs -o "$out/tests"
"$out/tests"
sh ../libsystem/build-protected.sh "$out"
clang --target=arm64-apple-macos14 -c abort.S -o "$out/abort.o"
clang --target=arm64-apple-macos14 -O1 -ffreestanding -fno-builtin -c caller.c -o "$out/caller.o"
link() {
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign "$@"
}
link -dylib -install_name /usr/lib/libSystem.B.dylib -o "$out/protected.dylib" \
    "$out/libsystem.o" "$out/protector.o" "$out/stdio.o" "$out/udivti3.o" "$out/abort.o"
link -fixup_chains -o "$out/caller" "$out/caller.o" "$out/protected.dylib"
if link -fixup_chains -o "$out/missing" "$out/caller.o" "$out/libSystem.B.dylib" 2>"$out/error"; then
    echo "caller linked without _abort" >&2
    exit 1
fi
grep 'undefined symbol: _abort' "$out/error"
rustc --edition=2021 dispatch_test.rs -o "$out/dispatch"
python3 -EB emulate.py "$out"
