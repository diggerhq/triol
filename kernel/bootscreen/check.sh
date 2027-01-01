#!/usr/bin/env bash
# V01 checks. Usage: kernel/bootscreen/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), Rust host tests, checker tests and
# the four guest builds (clean, skip-display, wrong-stride, skip-input).
# --qemu: boots each build with a ramfb display, takes a QMP screendump and reads
# it back (check.py). Both display negatives must fail on the screen alone; the
# skip-input negative must fail on the echoed challenge.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, python3
# and, for --qemu, qemu-system-aarch64 10 listing virt-8.2 and the ramfb device.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/v01-evidence}
[ $# -gt 0 ] && shift  # remaining args go to check.py (e.g. --update-golden)
T=aarch64-unknown-none-softfloat
M=kernel/bootscreen/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --lib --tests --target-dir build/v01-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/v01 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/v01-host
python3 -I kernel/bootscreen/test_check.py -v
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/v01
for f in skip-display wrong-stride skip-input; do
    cargo build $F --manifest-path $M --release --target $T --target-dir build/v01-$f --features $f
done
C=build/v01/$T/release/tirol-bootscreen
readelf -h -l -W "$C" > "$OUT/readelf.txt"

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU screen cases"
    python3 -I kernel/bootscreen/check.py "$C" build/v01-skip-display/$T/release/tirol-bootscreen \
        build/v01-wrong-stride/$T/release/tirol-bootscreen build/v01-skip-input/$T/release/tirol-bootscreen --out "$OUT" "$@"
fi
echo "CHECK PASS"
