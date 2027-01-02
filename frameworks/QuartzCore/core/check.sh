#!/usr/bin/env bash
# M03 checks. Usage: frameworks/QuartzCore/core/check.sh [out-dir]   (from anywhere)
# fmt, clippy (host and the bare guest target), unit and integration tests, the
# no_std guest-target build, then the scene: a clean run must match the independent
# oracle (frame list and E03 pixels), and the double-commit fault must fail the
# frame-count check. Needs rustup 1.90.0 with aarch64-unknown-none-softfloat,
# clippy, rustfmt and python3. No network, no QEMU.
set -euo pipefail
cd "$(dirname "$0")/../../.."
OUT=${1:-build/m03-evidence}
T=aarch64-unknown-none-softfloat
M=frameworks/QuartzCore/core/Cargo.toml
F="--offline --locked"
rm -rf "$OUT" build/m03-run build/m03-neg
mkdir -p "$OUT" build/m03-run build/m03-neg

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/m03-host -- -D warnings
cargo clippy $F --manifest-path $M --lib --release --target $T --target-dir build/m03 -- -D warnings
echo "== unit and integration tests"
cargo test $F --manifest-path $M --target-dir build/m03-host
echo "== guest-target core (no_std)"
cargo build $F --manifest-path $M --lib --release --target $T --target-dir build/m03
echo "== scene-v0 (clean, double-commit)"
M03_OUT=$PWD/build/m03-run cargo test $F --release --manifest-path $M --target-dir build/m03-host --test scene -- --nocapture
M03_OUT=$PWD/build/m03-neg cargo test $F --release --manifest-path $M --features double-commit --target-dir build/m03-neg-host --test scene -- --nocapture
python3 frameworks/QuartzCore/core/check.py --clean build/m03-run --negative build/m03-neg --out "$OUT"
echo "CHECK PASS"
