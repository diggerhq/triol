#!/bin/sh
# B05 check: format, lint, host tests, vector, bare-metal build. Run from anywhere.
# A04 payloads: A04_DIR=<dir with success.macho and guard_fault.macho>; when unset and
# llvm-mc is on PATH they are built from fixtures/static into the target directory.
# Optional: MUTATE=1 runs the mutation sweep (mutants.py).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
if [ -z "${A04_DIR:-}" ] && command -v llvm-mc >/dev/null 2>&1; then
  A04_DIR="$(pwd)/$CARGO_TARGET_DIR/a04"
  case "$CARGO_TARGET_DIR" in /*) A04_DIR="$CARGO_TARGET_DIR/a04" ;; esac
  ASM=llvm OUT="$A04_DIR" sh ../../fixtures/static/build.sh
fi
[ -n "${A04_DIR:-}" ] && export A04_DIR || echo "B05 check: A04 launch NOT RUN (no A04_DIR, no llvm-mc)"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test a04 -q -- --nocapture
cargo build --locked --target aarch64-unknown-none-softfloat
if [ -n "${MUTATE:-}" ]; then python3 mutants.py; fi
echo "B05 check: pass"
