#!/bin/sh
# F02 check: format, lint, host tests, negative controls, bare-metal build.
# `--qemu` also boots the guest probe (needs qemu-system-aarch64, clang, ld.lld, llvm-objcopy).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 mutants.py
if [ "${1:-}" = "--qemu" ]; then
  python3 qemu/run.py
fi
echo "F02 check: pass"
