#!/bin/sh
# K11 check: format, lint, host tests (stub lifecycle, vector replay), the bare-metal
# build, the mutation controls, and the F06 adapter when kernel/process (F06) is present.
# Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I mutants.py
if [ -f ../process/Cargo.toml ]; then
  (cd f06 && CARGO_TARGET_DIR="../$CARGO_TARGET_DIR/f06" && export CARGO_TARGET_DIR \
    && cargo fmt -- --check \
    && cargo clippy --locked --all-targets -- -D warnings \
    && cargo test --locked \
    && cargo build --locked --target aarch64-unknown-none-softfloat)
  echo "F06 adapter: pass"
else
  echo "F06 adapter: skipped (kernel/process is F06's, not on this base; tools/with-f06.sh)"
fi
echo "K11 check: pass"
