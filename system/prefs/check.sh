#!/bin/sh
set -eu
cd "$(dirname "$0")"
unset TIROL_WRITE_VECTOR
rustc -V
python3 -V
sha256sum vectors/bplist.json
cargo fmt -- --check
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo test --locked --all-features
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I tools/plist_check.py vectors/bplist.json
python3 -I tools/mutants.py
