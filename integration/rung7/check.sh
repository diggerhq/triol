#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
here=$PWD/integration/rung7
python3 -Bm integration.rung7.capture "$here/evidence"
echo "Draft only: using tests/provider.c in place of objc4, CF and Foundation"
out=$(mktemp -d)
echo "Artifacts: $out"
export PYTHONDONTWRITEBYTECODE=1 TIROL_C06_FIXTURES="$out"
cf=(-target arm64-apple-macos14 -nostdinc -O1 -fno-builtin -fno-stack-protector)
ld=(-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign
    -no_function_starts -no_data_in_code_info -fixup_chains)
install=/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation
headers=frameworks/Foundation/core
[[ -f $headers/Foundation.h ]] || headers=$here/tests
clang "${cf[@]}" -I"${N02_INCLUDE:-$headers}" -c "$here/hello.m" -o "$out/hello.o"
sh runtime/libsystem/build-protected.sh "$out"
sh runtime/start/guest/build.sh "$out"
clang "${cf[@]}" -c "$here/tests/provider.c" -o "$out/provider.o"
ld64.lld "${ld[@]}" -dylib -install_name "$install" -o "$out/libc06.dylib" \
    "$out/provider.o" "$out/libSystem.B.dylib"
symbols=$(llvm-nm -gjU "$out/libc06.dylib" | paste -sd, -)
cat >"$out/Foundation.tbd" <<TBD
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '$install'
exports:
  - targets: [ arm64-macos ]
    symbols: [ $symbols ]
...
TBD
ld64.lld "${ld[@]}" -pagezero_size 0x4000 -o "$out/c06prog" \
    "$out/hello.o" "$out/libSystem.B.dylib" "$out/Foundation.tbd"
python3 -I runtime/start/tools/round_linkedit.py "$out"/{c06prog,libSystem.B.dylib,libc06.dylib}

# C06 embeds all variants even when running just one launch.
for variant in noinit badfixup; do ln -s libc06.dylib "$out/libc06-$variant.dylib"; done
mkdir -p "$out/integration/dynamic"
ln -s "$PWD/kernel" "$PWD/runtime" "$out/"
k=$out/integration/dynamic/kernel
cp -R integration/dynamic/kernel "$k"
sed -i "s@/usr/lib/libc06.dylib@$install@; s@/bin/c06prog@/bin/rung7@" "$k/src/guest.rs"
sed -i "s/let missing = if/let _missing = if/; s/let malformed = if/let _malformed = if/" "$k/src/guest.rs"
sed -i '/^            (2, good, second),$/d; /^            ([34], source(/d' "$k/src/guest.rs"
target=aarch64-unknown-none-softfloat
if command -v rustup >/dev/null; then
    export PATH="$(dirname "$(rustup which cargo)"):$PATH"
fi
cargo build --offline --locked --manifest-path "$k/Cargo.toml" --target "$target" --target-dir "$out/target"
elf=$out/target/$target/debug/tirol-dynamic
sha256sum "$out"/{c06prog,libc06.dylib,libSystem.B.dylib,dyld,Foundation.tbd} "$elf"
python3 -m integration.rung7.capture "$out" "$elf"
