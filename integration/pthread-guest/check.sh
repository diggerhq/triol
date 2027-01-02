#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
root=$(cd ../.. && pwd)
start=$root/runtime/start
out=$(mktemp -d)
echo "Artifacts: $out"
pin=af357169d3d8585817ec390da8c3783804ee28ca
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch origin "$pin"
git -C "$root" archive "$pin" runtime/libpthread | tar -xC "$out"
lib=$out/runtime/libpthread
cd "$out"
ln -s "$root/kernel" kernel
cargo +1.90.0 build --locked --offline --manifest-path "$start/Cargo.toml" --target-dir target --bin tstart
"$start/guest/build.sh" "$out"
"$start/fixtures/build.sh" "$out"
cc=(clang --target=arm64-apple-macos14 -march=armv8-a -ffreestanding -fno-builtin -nostdlib
    -mgeneral-regs-only -mstrict-align -ffixed-x18 -fno-stack-protector -fno-unwind-tables
    -fno-asynchronous-unwind-tables -Wall -Wextra -Werror -Wno-unused-command-line-argument -I "$lib/include" -I "$lib/src")
ld=(ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign
    -no_function_starts -no_data_in_code_info -fixup_chains)
sys=/usr/lib/libSystem.B.dylib
pthread=/usr/lib/system/libsystem_pthread.dylib
"${cc[@]}" -O1 -DTIROL -c "$here/probe.c" -o probe.o
for variant in good twice; do
    mkdir "$variant"
    src=$lib/src/sync.c
    if [[ $variant == twice ]]; then
        sed '/^    fn();$/a\    fn();' "$src" > twice/sync.c
        src=$out/twice/sync.c
    fi
    "${cc[@]}" -O2 -fvisibility=hidden -c "$lib/src/sys.c" "$src" "$lib/src/pthread.c"
    dylib=$variant/libsystem_pthread.dylib
    "${ld[@]}" -dylib -install_name "$pthread" -compatibility_version 1.0.0 -current_version 1.0.0 \
        -o "$dylib" sys.o sync.o pthread.o
    if [[ $variant == good ]]; then
        "${ld[@]}" -pagezero_size 0x4000 -o probe probe.o libSystem.B.dylib "$dylib"
        python3 -I "$start/tools/round_linkedit.py" probe
    fi
    python3 -I "$start/tools/round_linkedit.py" "$dylib"
    sha256sum probe "$dylib"
    target/debug/tstart --main /bin/probe --arg /bin/probe --out "$variant" \
        --image /bin/probe=probe --image "$sys=libSystem.B.dylib" --image "$pthread=$dylib" \
        --interp /usr/lib/dyld=dyld --lo 44000000 --slide /bin/probe=45000000 \
        --slide "$sys=46000000" --slide "$pthread=47000000" --interp-slide 48000000 \
        --store-va 49000000 --handoff-va 4a000000 --stack-top 4b000000 > "$variant/plan.json" || { cat "$variant/plan.json"; exit 1; }
done
mkdir -p adapter/test
cp -R "$lib/qemu" adapter/test/
cd adapter/test/qemu
patch -p0 < "$here/launch.patch"
cargo +1.90.0 build --locked --offline --target aarch64-unknown-none-softfloat --target-dir "$out/target"
cd "$out"
python3 -I "$here/run.py"
