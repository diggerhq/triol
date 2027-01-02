#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=$(mktemp -d)
echo "Artifacts: $out"
export TIROL_C06_FIXTURES="$out"
export PYTHONDONTWRITEBYTECODE=1
python3 -I runtime/objc/tools/build.py --out "$out" ${R01_NCSA_CACHE:+--ncsa-cache "$R01_NCSA_CACHE"}
sh runtime/libsystem/build-protected.sh "$out"
sh runtime/start/guest/build.sh "$out"
for variant in good wrong; do
    flags=()
    if [[ $variant == wrong ]]; then flags=(-DWRONG_SELECTOR); fi
    clang -target arm64-apple-macosx14.0 -nostdinc -fno-builtin -O1 \
        -Wno-objc-protocol-method-implementation "${flags[@]}" -c "$here/hello.m" -o "$out/$variant.o"
done
python3 "$here/link.py" "$out"
python3 -I runtime/start/tools/round_linkedit.py "$out"/{good,wrong,libSystem.B.dylib}

# Mirror C06's relative paths. Only the disposable kernel copy needs adaptation.
mkdir -p "$out/integration/dynamic"
ln -s "$PWD/runtime" "$PWD/kernel" "$out/"
k="$out/integration/dynamic/kernel"
cp -R integration/dynamic/kernel "$k"
sed -i 's@/usr/lib/libc06.dylib@/usr/lib/libobjc.A.dylib@' "$k/src/guest.rs"
sed -i 's/let missing = if cfg!/let _missing = if cfg!/; s/let malformed = if cfg!/let _malformed = if cfg!/' "$k/src/guest.rs"
sed -i '/^            (2, good, second),$/d; /^            ([34], source(/d' "$k/src/guest.rs"
for name in libc06 libc06-noinit libc06-badfixup; do
    ln -s libobjc.A.dylib "$out/$name.dylib"
done
target=aarch64-unknown-none-softfloat
if command -v rustup >/dev/null; then
    export PATH="$(dirname "$(rustup which cargo)"):$PATH"
fi
sha256sum "$out"/{libobjc.A.dylib,libSystem.B.dylib,dyld}
blocked=0
for variant in good wrong; do
    cp "$out/$variant" "$out/c06prog"
    cargo build --offline --locked --manifest-path "$k/Cargo.toml" --target "$target" --target-dir "$out/target"
    elf="$out/target/$target/debug/tirol-dynamic"
    sha256sum "$out/c06prog" "$elf"
    for i in 1 2 3; do
        log="$out/$variant-$i.json"
        python3 -m qa.runner.t0 qemu "$elf" --input-addr 0x41000000 \
            --expect-file "$here/$variant.json" --out "$log" || {
            [[ $? == 1 ]] || exit 2
            python3 "$here/verify.py" "$log"
            blocked=$((blocked+1))
        }
        if [[ $variant == wrong ]]; then break; fi
    done
done
python3 "$here/verify.py" "$out"
if (( blocked )); then
    echo "BLOCKED: $blocked/4 boots refused before main by the link planner"
    [[ $blocked == 4 ]] || exit 1
    # The strict runner rejects diagnostic output. Use a separate boot to
    # identify the refusing image and symbol, never as a success transcript.
    cp "$out/good" "$out/c06prog"
    cargo build --offline --locked --manifest-path "$k/Cargo.toml" --target "$target" \
        --target-dir "$out/diagnostic" --features diag
    timeout 15 qemu-system-aarch64 \
        -machine virt-8.2,gic-version=3,virtualization=off,secure=off -accel tcg \
        -cpu max -smp 1 -m 512M -display none -monitor none -serial stdio -nic none \
        -no-reboot -kernel "$out/diagnostic/$target/debug/tirol-dynamic" \
        -device loader,addr=0x41000000,data=0x12345678,data-len=4 | tee "$out/diag.log"
    grep -Fq 'image: "/usr/lib/libobjc.A.dylib", kind: Unsupported(FlatLookup)' "$out/diag.log"
    [[ ${1:-} == --reproduce-stop ]] || exit 1
elif [[ ${1:-} == --reproduce-stop ]]; then
    echo "Stop no longer reproduced"
    exit 1
fi
