#!/bin/sh
# K07 check: format, lint, host tests (positive probe walk and negative paths), planted-bug
# controls (mutants.py) and the bare-metal build. Run from anywhere.
# `--qemu` also boots the EL0 guest (needs python3 and qemu-system-aarch64; links with rust-lld).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 mutants.py
if [ "${1:-}" = "--qemu" ]; then
  T=aarch64-unknown-none-softfloat
  cargo fmt --manifest-path qemu/Cargo.toml -- --check
  # Debug on purpose: tirol-traps' inline asm does not assemble in release (same as B06, K02).
  cargo build --locked --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
  K=build/qemu/$T/debug/tirol-iokit-qemu
  mkdir -p build/logs
  python3 qemu/run.py $K --expect qemu/expect/pass.txt --log build/logs/pass.txt >/dev/null
  # Negative control: the same run must not match a transcript where the unimplemented
  # selector is not logged as T0 UNSUPPORTED.
  sed '/^T0 UNSUPPORTED 1 iokit_method_7$/d' qemu/expect/pass.txt >build/logs/unlogged.txt
  if python3 qemu/run.py $K --expect build/logs/unlogged.txt >/dev/null 2>&1; then
    echo "negative qemu: run matched a transcript without T0 UNSUPPORTED for selector 7"; exit 1
  fi
  echo "qemu: transcript matches qemu/expect/pass.txt, unlogged-selector transcript rejected"
fi
echo "K07 check: pass"
