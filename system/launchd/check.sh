#!/bin/sh
# Y01 check: format, lint, host tests (plist readers, launchd and launchctl over F04's
# trap layer, vector replay), bare-metal build, the independent vector model, the I01
# import check, and the planted-bug negative controls (mutants.py). Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I vectors/model.py vectors/v0.json
python3 -I ../../policy/imports/imports.py --root ../.. check system/launchd/third_party/launchd-842
python3 -I mutants.py
echo "Y01 check: pass"
