#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR
CARGO_TARGET_DIR=$(mktemp -d)
trap 'rm -rf "$CARGO_TARGET_DIR"' EXIT
target=aarch64-unknown-none-softfloat
build() {
    cargo rustc --manifest-path tests/Cargo.toml --locked --offline --release \
        --target "$target" "$@" -- -C "link-arg=-T$PWD/tests/link.ld"
}
build
elf=$CARGO_TARGET_DIR/$target/release/i05-probe
cp "$elf" "$CARGO_TARGET_DIR/normal"
build --features drop-tail
python3 -I tests/run.py "$CARGO_TARGET_DIR/normal" "$elf" "$@"
