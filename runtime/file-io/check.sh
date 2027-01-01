#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_DIR="$out/target"
cargo build --locked --offline --target aarch64-unknown-none-softfloat
root=$(cd ../.. && pwd)
kernel=$out/integration/dynamic/kernel
mkdir -p "$kernel"
ln -s "$root/kernel" "$root/runtime" "$out/"
src=$root/integration/dynamic/kernel
cp -R "$src/src" "$src/build.rs" "$src/link.ld" "$src/Cargo.toml" "$kernel/"
patch -s -d "$kernel" -p0 < guest.patch
echo '
[dependencies.tirol-file-io]
path = "../../../runtime/file-io"' >> "$kernel/Cargo.toml"
sh ../../integration/dynamic/fixtures/build.sh "$out/images"
sh ../libsystem/build-protected.sh "$out/objects"
python3 -I guest.py "$out"
