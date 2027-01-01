#!/usr/bin/env bash
# K05 checks. Usage: kernel/vfs-darwin/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host tests, the swap-case negative control (the
# case tests must fail), a syntax check of the Mac probe, the guest build.
# --qemu: the four scenarios in the QEMU guest (check.py), then the swap-case guest, whose
# case scenarios must fail.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, python3, a C
# compiler (cc), and for --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/k05-evidence}
T=aarch64-unknown-none-softfloat
D=kernel/vfs-darwin
M=$D/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/k05-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/k05 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/k05-host
echo "== negative control: swap-case must fail both case tests"
if cargo test $F --manifest-path $M --target-dir build/k05-host --features swap-case --test scenario \
    > "$OUT/neg-swap-case.log" 2>&1; then
    echo "CHECK FAIL: case tests pass with the case modes swapped"; exit 1
fi
for t in case_insensitive_volume case_sensitive_volume; do
    grep -q "^test $t ... FAILED" "$OUT/neg-swap-case.log" || { echo "CHECK FAIL: $t did not fail"; exit 1; }
done
echo "negative control failed as required"
echo "== Mac probe syntax (Linux shim)"
cc -std=c11 -D_DEFAULT_SOURCE -D_POSIX_C_SOURCE=200809L -Wall -Wextra -Werror -fsyntax-only \
    -I$D/tools $D/tools/attrprobe.c
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/k05
cargo build $F --manifest-path $M --release --target $T --target-dir build/k05-swap --features swap-case
G=build/k05/$T/release/tirol-vfs-darwin

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU scenarios"
    python3 -I $D/check.py "$G" --out "$OUT"
    echo "== negative control: the swap-case guest must fail both case scenarios"
    if python3 -I $D/check.py build/k05-swap/$T/release/tirol-vfs-darwin --out "$OUT/neg-swap-case" \
        > "$OUT/neg-swap-case-qemu.log" 2>&1; then
        echo "CHECK FAIL: QEMU case scenarios pass with the case modes swapped"; exit 1
    fi
    cat "$OUT/neg-swap-case-qemu.log"
    for s in case-ci case-cs; do
        grep -q "^FAIL $s " "$OUT/neg-swap-case-qemu.log" || { echo "CHECK FAIL: $s did not fail"; exit 1; }
    done
    echo "negative control failed as required"
fi
echo "CHECK PASS"
