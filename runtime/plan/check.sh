#!/usr/bin/env bash
# A12 link-plan check. Run from anywhere: runtime/plan/check.sh
# Needs: cargo (rust >= 1.85), python3, llvm-objdump (set TIROL_PLAN_NO_LLVM=1 to report the
# LLVM cross-check as SKIPPED instead of failing), rustup target aarch64-unknown-none-softfloat
# for the no_std build (set TIROL_PLAN_NO_NOSTD=1 to report it SKIPPED).
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
elif [ "${TIROL_PLAN_NO_NOSTD:-}" = 1 ]; then
  echo "SKIPPED no_std build (TIROL_PLAN_NO_NOSTD=1)"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed (rustup target add aarch64-unknown-none-softfloat)"; exit 1
fi
cargo build --locked -q --bin tplan
python3 -I check.py
