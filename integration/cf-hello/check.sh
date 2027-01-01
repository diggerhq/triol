#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
here=$PWD/integration/cf-hello
work=$(mktemp -d)
echo "R03-2 logs and images: $work"
export TIROL_C06_FIXTURES=$work/images
images=$TIROL_C06_FIXTURES
sh integration/dynamic/fixtures/build.sh "$images"
install=/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation
cc=(clang --target=arm64-apple-macos14 -O2 -nostdinc -ffreestanding -fno-builtin -fno-stack-protector)
ld=(ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign
    -no_function_starts -no_data_in_code_info -no_fixup_chains)
system=$images/libSystem.B.dylib
provider=$images/libc06.dylib
header=${R03_HEADER:-$PWD/frameworks/CoreFoundation/probe/cf_api.h}
if [[ -n ${R03_HEADER:-} ]]; then test -f "$header"; fi
if [[ -n ${R03_DYLIB:-} ]]; then
    echo "R03 provider"
    test -f "$R03_DYLIB"
    cp "$R03_DYLIB" "$provider"
    test -f "$header"
else
    echo "BLOCKED R03 Darwin dylib absent. Testing caller with test double only."
    "${cc[@]}" -c "$here/tests/provider.c" -o "$work/provider.o"
    "${ld[@]}" -dylib -install_name "$install" -o "$provider" "$work/provider.o" "$system"
    python3 -I runtime/start/tools/round_linkedit.py "$provider"
fi
llvm-objdump --macho --dylib-id "$provider" | grep -Fx "$install"
# Generate a link-only TBD from the actual guest exports until L15-4.
symbols=$(llvm-nm -gjU "$provider" | grep -E '^_k?CF' | LC_ALL=C sort | paste -sd, - | sed 's/,/, /g')
cat > "$work/CF.tbd" <<TBD
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '$install'
exports:
  - targets: [ arm64-macos ]
    symbols: [ $symbols ]
...
TBD
if [[ -f $header ]]; then cc+=("-DR03_HEADER=\"$(realpath "$header")\""); fi
# Stage C06 with only the store key changed. Launch 3 drops the provider.
mkdir -p "$work/integration/dynamic"
ln -s "$PWD/kernel" "$PWD/runtime" "$work/"
kernel=$work/integration/dynamic/kernel
cp -R integration/dynamic/kernel "$kernel"
grep -q '"/usr/lib/libc06.dylib"' "$kernel/src/guest.rs"
sed -i "s|/usr/lib/libc06.dylib|$install|g" "$kernel/src/guest.rs"
target=aarch64-unknown-none-softfloat
for mode in normal latin1; do
    if [[ $mode = latin1 ]]; then cc+=(-DWRONG_ENCODING); fi
    "${cc[@]}" -c "$here/hello.c" -o "$work/$mode.o"
    "${ld[@]}" -pagezero_size 0x4000 -o "$images/c06prog" "$work/$mode.o" "$system" "$work/CF.tbd"
    python3 -I runtime/start/tools/round_linkedit.py "$images/c06prog"
    llvm-objdump --macho --dylibs-used "$images/c06prog"
    sha256sum "$images/c06prog" "$provider"
    cargo build --offline --locked --manifest-path "$kernel/Cargo.toml" --target "$target" \
        --features neg-good-fixup --target-dir "$work/target"
    python3 -I "$here/tests/boot.py" "$work" "$work/target/$target/debug/tirol-dynamic" "$mode"
done
