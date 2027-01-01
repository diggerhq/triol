#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$PATH:/usr/sbin:/sbin"
target=aarch64-unknown-none-softfloat
cargo fmt --check
cargo build --release --locked --target "$target"
python3 -I check.py "${CARGO_TARGET_DIR:-target}/$target/release/tirol-ext2"
