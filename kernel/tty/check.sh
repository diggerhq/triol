#!/bin/sh
# K14 check: format, lint, host tests (line discipline, job control, ptys, the scripted
# serial session and its wrong-process-group negative control), the bare-metal build and
# the mutation sweep. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I mutants.py
echo "K14 check: pass"
