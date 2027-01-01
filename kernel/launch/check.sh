#!/usr/bin/env bash
# B07 check: launch a prepared address space. Run from anywhere: kernel/launch/check.sh (exit 0 = pass)
# Needs: kernel/tasks (B05, PR 33) and runtime/start (C05, PR 41) in the tree; cargo 1.90.0 with
# target aarch64-unknown-none-softfloat; clang and ld64.lld (LLVM >= 18); qemu-system-aarch64; python3.
# Optional: MUTATE=1 runs the planted-bug sweep (tools/mutants.sh).
set -euo pipefail
cd "$(dirname "$0")"
missing=""
[ -f ../tasks/Cargo.toml ] || missing="$missing kernel/tasks(B05,PR33)"
[ -f ../../runtime/start/Cargo.toml ] || missing="$missing runtime/start(C05,PR41)"
if [ -n "$missing" ]; then
  echo "BLOCKED B07 needs:$missing"; exit 1
fi
cargo fmt --check
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed"; exit 1
fi
if [ -n "${MUTATE:-}" ]; then bash tools/mutants.sh; fi
out="${B07_OUT:-target/b07-qemu}"
rm -rf "$out"
python3 -I tools/qemu.py "$out"
