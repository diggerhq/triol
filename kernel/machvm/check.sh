#!/bin/sh
# K02 check: format, lint, host tests (positive case, negative control, pinned vectors/v0.json),
# planted-bug controls (mutants.py) and the bare-metal build. Run from anywhere.
# `--qemu` also boots the EL0 guest (needs python3 and qemu-system-aarch64; links with rust-lld).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d["v"]==0 and d["steps"]; print("v0.json:", len(d["steps"]), "steps")' vectors/v0.json
python3 mutants.py
if [ "${1:-}" = "--qemu" ]; then
  T=aarch64-unknown-none-softfloat
  cargo fmt --manifest-path qemu/Cargo.toml -- --check
  # Debug on purpose: tirol-traps' inline asm does not assemble in release (same as B06).
  cargo build --locked --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
  K=build/qemu/$T/debug/tirol-machvm-qemu
  mkdir -p build/logs
  python3 qemu/run.py $K --expect qemu/expect/pass.txt --log build/logs/pass.txt >/dev/null
  # Negative control: the same run must not match a transcript where the read-only store
  # reports KERN_INVALID_ADDRESS (1) instead of KERN_PROTECTION_FAILURE (2).
  sed 's/store_to_read_only exception=1 code=2/store_to_read_only exception=1 code=1/' qemu/expect/pass.txt >build/logs/wrong-code.txt
  if python3 qemu/run.py $K --expect build/logs/wrong-code.txt >/dev/null 2>&1; then
    echo "negative qemu: run matched a transcript with the wrong bad-access code"; exit 1
  fi
  echo "qemu: transcript matches qemu/expect/pass.txt, wrong-code transcript rejected"
fi
echo "K02 check: pass"
