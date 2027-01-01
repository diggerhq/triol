#!/usr/bin/env bash
# F09 checks. Usage: drivers/virtio/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), Rust host tests, the trust-length negative
# control (must fail), host-side mutation tests, guest builds, readelf W+X check.
# --qemu: 11 QEMU cases (check.py), then the no-full-reserve negative build, whose
# disk-full case must fail.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3,
# and for --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/f09-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/virtio/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/f09-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/f09 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/f09-host
echo "== negative control: trust-length must fail the short-I/O tests"
if cargo test $F --manifest-path $M --target-dir build/f09-host --features trust-length short > "$OUT/neg-trust-length.log" 2>&1; then
    echo "CHECK FAIL: short I/O tests pass without the length check"; exit 1
fi
grep -q "short_io_requires_recovery ... FAILED" "$OUT/neg-trust-length.log" || { echo "CHECK FAIL: wrong negative failure"; exit 1; }
echo "negative control failed as required"
echo "== host-side mutation tests"
python3 -I drivers/virtio/test_check.py
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/f09
cargo build $F --manifest-path $M --release --target $T --target-dir build/f09-nfr --features no-full-reserve
C=build/f09/$T/release/tirol-virtio
readelf -h -l -W "$C" > "$OUT/readelf.txt"
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU cases"
    python3 -I drivers/virtio/check.py "$C" --out "$OUT"
    echo "== negative control: no-full-reserve must fail disk-full"
    if F9_CASES=disk-full python3 -I drivers/virtio/check.py build/f09-nfr/$T/release/tirol-virtio \
        --out "$OUT/neg-no-full-reserve" > "$OUT/neg-no-full-reserve.log" 2>&1; then
        echo "CHECK FAIL: disk-full passes without the terminator reservation"; exit 1
    fi
    grep -q "^FAIL disk-full" "$OUT/neg-no-full-reserve.log" || { echo "CHECK FAIL: wrong negative failure"; cat "$OUT/neg-no-full-reserve.log"; exit 1; }
    cat "$OUT/neg-no-full-reserve.log"
    echo "negative control failed as required"
fi
echo "CHECK PASS"
