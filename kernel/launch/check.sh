#!/usr/bin/env bash
# B07 check: launch a prepared address space. Run from anywhere: kernel/launch/check.sh (exit 0 = pass)
# Needs: kernel/tasks (B05); cargo 1.90.0 with target aarch64-unknown-none-softfloat.
# The C05 part (c05/: dynamic program on the host and in QEMU at EL0) also needs runtime/start
# (C05, PR 41), clang and ld64.lld (LLVM >= 18), qemu-system-aarch64 and python3; it prints
# NOT RUN when runtime/start is absent. Optional: MUTATE=1 runs the planted-bug sweep.
# The F08-4 part (qemu/: TPIDRRO_EL0 TSD and EL0 counter access seen from EL0 in QEMU) needs
# qemu-system-aarch64, python3 and LLVM (llvm-mc, llvm-objcopy, llvm-readobj).
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed"; exit 1
fi
if [ -n "${MUTATE:-}" ]; then bash tools/mutants.sh; fi
qemu/check.sh
if [ -f ../../runtime/start/Cargo.toml ]; then
  (cd c05 && cargo fmt --check && cargo test --locked -q)
  echo "PASS B07 with C05 host tests"
  out="${B07_OUT:-c05/target/b07-qemu}"
  rm -rf "$out"
  python3 -I c05/tools/qemu.py "$out"
else
  echo "NOT RUN B07 with C05 (runtime/start absent on this base; C05 is PR 41)"
fi
