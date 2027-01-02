#!/bin/sh
set -eu
cd qemu
export CARGO_TARGET_DIR="$QEMU_TARGET_DIR"
target=aarch64-unknown-none-softfloat
cargo fmt -- --check
cargo build --locked --target "$target"
elf="$CARGO_TARGET_DIR/$target/debug/tirol-bsd-proc-qemu"
mkdir -p "$EVIDENCE_DIR"
out=$(mktemp -d "$EVIDENCE_DIR/run.XXXXXXXX")
export PYTHONPATH=../../../qa/runner
python3 judge.py "$elf" "$out" pass
cargo build --locked --target "$target" --features break-exit-wake
python3 judge.py "$elf" "$out" wait4-dropped-wake
echo "A08 records: $out"
