#!/usr/bin/env bash
# C03 loader check. Run from anywhere: runtime/linker/check.sh   (exit 0 = pass)
# Needs: clang, ld64.lld, llvm-nm, cargo (Rust >= 1.85, repo pins 1.90.0), python3, llvm-objdump (TIROL_LINKER_NO_LLVM=1
# reports that cross-check SKIPPED), target aarch64-unknown-none-softfloat for the no_std build.
# MUTATE=1 also runs the mutation sweep (30 planted bugs, each must fail the tests).
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
rm -f target/c03-outcomes.json
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed"; exit 1
fi
if grep -rniE '\belf\b' src/ | grep -viE '^\S+:\s*//' | grep -q .; then
  echo "FAIL ELF handling found in src/ (Mach-O and ELF semantics stay separate)"; exit 1
fi
echo "PASS no ELF code path in src/"
python3 -I check.py
if [ "${MUTATE:-}" = 1 ]; then python3 -I mutate.py; fi
