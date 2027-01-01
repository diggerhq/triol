#!/bin/sh
# Build the F08-5 guest inputs into OUT (never committed):
#   gofmt.darwin-arm64   F08's pinned subject (runtime/languages/go/build.sh), hash-checked
#   libSystem.B.dylib    C04's protected provider
#   libresolv.9.dylib    empty stand-in (stub, see resolv-stub.c)
#   dyld                 C05's interpreter
#   ok.go, bad.go        F08's case inputs
# Link flags follow C06 (integration/dynamic/fixtures/build.sh).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=$1
mkdir -p "$out"
PIN="$root/runtime/languages/go/gofmt.pin.json"
sh "$root/runtime/languages/go/build.sh" "$out/go" >&2
want=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["subject"]["sha256"])' "$PIN")
got=$(sha256sum "$out/go/gofmt.darwin-arm64" | cut -d' ' -f1)
[ "$got" = "$want" ] || { echo "BAD_HASH gofmt $got want $want" >&2; exit 1; }
cp "$out/go/gofmt.darwin-arm64" "$out/gofmt.darwin-arm64"
LF="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info -no_fixup_chains"
CF="--target=arm64-apple-macos14 -O2 -fno-stack-protector -fno-builtin -ffreestanding"
sh "$root/runtime/libsystem/build-protected.sh" "$out"
clang $CF -c "$here/resolv-stub.c" -o "$out/resolv-stub.o"
ld64.lld $LF -dylib -compatibility_version 1.0.0 -current_version 1.0.0 \
  -install_name /usr/lib/libresolv.9.dylib -o "$out/libresolv.9.dylib" "$out/resolv-stub.o"
python3 -I "$root/runtime/start/tools/round_linkedit.py" "$out/libSystem.B.dylib" "$out/libresolv.9.dylib"
sh "$root/runtime/start/guest/build.sh" "$out"
cp "$root/runtime/languages/tests/cases/ok.go" "$root/runtime/languages/tests/cases/bad.go" "$out/"
rm -f "$out"/*.o
