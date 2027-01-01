#!/bin/sh
# L14 check: format, lint, host tests (codec, XPC connections over F04's trap layer with
# F05's bootstrap server as launchd stand-in, wire vectors pinned in vectors/v0.json),
# the independent byte model, bare-metal build, planted-bug negative controls, the I01
# import check and the per-dylib licence report. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I vectors/model.py vectors/v0.json
python3 -I mutants.py
cd ../..
python3 -I policy/imports/imports.py check runtime/xpc/third_party/darling-libxpc
python3 -I policy/imports/imports.py dylibs runtime/xpc/dylibs.json
echo "L14 check: pass"
