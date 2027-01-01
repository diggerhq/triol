#!/bin/sh
# K02 check: format, lint, host tests (positive case, negative control, pinned vectors/v0.json),
# planted-bug controls (mutants.py) and the bare-metal build. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d["v"]==0 and d["steps"]; print("v0.json:", len(d["steps"]), "steps")' vectors/v0.json
python3 mutants.py
echo "K02 check: pass"
