#!/bin/sh
# F05 check: format, lint, host tests (codec, bootstrap server over F04's trap layer,
# random walks, wire vectors pinned in vectors/v0.json), bare-metal build, and the
# planted-bug negative controls (mutants.py). Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d["v"]==0 and len(d["messages"])==6; print("v0.json:", len(d["messages"]), "messages")' vectors/v0.json
python3 -I mutants.py
echo "F05 check: pass"
