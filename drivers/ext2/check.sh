#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$PATH:/usr/sbin:/sbin"
target=aarch64-unknown-none-softfloat
(cd ../fs-api && cargo fmt --check && cargo test --locked)
cargo test --locked -p tirol-virt-disk
cargo fmt --all --check
cargo test --locked --test failures
cargo build --release --locked --target "$target"
python3 -I check.py "${CARGO_TARGET_DIR:-target}/$target/release/tirol-ext2"
cargo build --release --locked --target "$target" --features create-probe
python3 -I check.py "${CARGO_TARGET_DIR:-target}/$target/release/tirol-ext2" --create
