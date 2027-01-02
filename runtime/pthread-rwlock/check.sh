#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
pin=af357169d3d8585817ec390da8c3783804ee28ca
out=$(mktemp -d)
echo "L06-4 logs and build: $out"
repo=../..
if ! git -C "$repo" cat-file -e "$pin^{commit}" 2>/dev/null; then
  # Shallow Actions checkouts lack the worker commit.
  repo="$out/pin.git"
  git init -q --bare "$repo"
  git -C "$repo" fetch --depth=1 https://github.com/diggerhq/triol.git "$pin"
fi
git -C "$repo" archive "$pin" runtime/libpthread | tar -xC "$out"
ln -s "$(realpath ../../kernel)" "$out/kernel"
lib="$out/runtime/libpthread"
(cd "$lib/qemu" && cargo +1.90.0 build --locked --offline \
  --target aarch64-unknown-none-softfloat --target-dir ../build/qemu)
python3 -I check.py "$lib" "${1:-100}" | tee "$out/check.log"
