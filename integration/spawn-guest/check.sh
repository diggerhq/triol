#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
d=integration/spawn-guest
out=$(mktemp -d)
echo "Logs and local artifacts in $out"
export TIROL_C06_FIXTURES=$out/images
f=$TIROL_C06_FIXTURES
sh integration/dynamic/fixtures/build.sh "$f"
case ${1:-guest} in
  probe) src=probe.S; libs=("$f/libSystem.B.dylib" "$f/libc06.dylib") ;;
  guest) src=spawn.c; libs=("$d/libSystem.tbd") ;;
  *) exit 2 ;;
esac
clang --target=arm64-apple-macos14 -O2 -Wall -Wextra -ffreestanding -fno-builtin \
  -fno-stack-protector -c "$d/$src" -o "$out/main.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
  -no_function_starts -no_data_in_code_info -no_fixup_chains -pagezero_size 0x4000 \
  -o "$f/c06prog" "$out/main.o" "${libs[@]}"
python3 -I runtime/start/tools/round_linkedit.py "$f/c06prog"
if [[ $src == spawn.c ]]; then
  python3 -I integration/signatures/fixtures.py "$f"
  cp "$f/c06prog.signed" "$f/c06prog"
fi
sha256sum "$f/c06prog"
target=aarch64-unknown-none-softfloat
cargo build --offline --locked --manifest-path integration/dynamic/kernel/Cargo.toml \
  --target "$target" --target-dir "$out/kernel"
python3 -m qa.runner.t0 qemu "$out/kernel/$target/debug/tirol-dynamic" \
  --input-addr 0x41000000 --expect-file "$d/${1:-guest}.json" --out "$out/run"
