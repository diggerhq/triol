#!/bin/sh
# Y03 check: host tests over the F04 Mach model, the independent vector model,
# planted-bug mutants and the no_std guest build. No network, no guest run.
set -eu
cd "$(dirname "$0")"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I vectors/model.py vectors/v0.json
python3 -I mutants.py
echo "Y03 check: pass"
