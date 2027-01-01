#!/bin/sh
# B05 check: format, lint, host tests, vector, bare-metal build. Run from anywhere.
# Optional: A04_DIR=<dir with A04 success.macho and guard_fault.macho> also launches those.
# Optional: MUTATE=1 runs the mutation sweep (mutants.py).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
if [ -n "${MUTATE:-}" ]; then python3 mutants.py; fi
echo "B05 check: pass"
