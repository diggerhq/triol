#!/bin/sh
# Z01 checks. Host-only by default; --qemu adds the image build, reproducibility and boot scenarios.
# Needs: rust toolchain from rust-toolchain.toml (with aarch64-unknown-none-softfloat), python3,
# and for --qemu qemu-system-aarch64 (virt-8.2 machine).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
cd "$here/guest"
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo clippy --offline --locked --release --target aarch64-unknown-none-softfloat --bin tirol-sysboot -- -D warnings
cargo test --offline --locked
cd "$repo"
python3 -I packaging/image/tools/test_sysimg.py
if [ "${1:-}" = "--qemu" ]; then
  out=${Z01_OUT:-$here/build/check}
  rm -rf "$out"
  python3 -I packaging/image/tests/scenarios.py --out "$out" --qemu
fi
echo "Z01 CHECK PASS"
