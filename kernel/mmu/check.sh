#!/usr/bin/env bash
# B01 checks. Usage: kernel/mmu/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), Rust host tests, checker tests,
# the three guest builds (clean and two negative controls), readelf evidence.
# --qemu: the link harness under QEMU at 256 and 512 MiB, plus the negative builds.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, readelf, python3 and,
# for --qemu, qemu-system-aarch64 10 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/b01-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/mmu/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/b01-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/b01 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/b01-host
python3 -I kernel/mmu/test_check.py -v
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/b01
for f in skip-tlbi keep-alias; do
    cargo build $F --manifest-path $M --release --target $T --target-dir build/b01-$f --features $f
done
C=build/b01/$T/release/tirol-mmu
readelf -h -l -S -W "$C" > "$OUT/readelf.txt"
readelf -s -W "$C" | grep -E ' __(boot_start|text_end|rodata_end|rw_end|stack_bottom|stack_top)$' > "$OUT/symbols.txt"
[ "$(wc -l < "$OUT/symbols.txt")" -eq 6 ] || { echo "CHECK FAIL: linker symbols missing"; exit 1; }
# No loadable segment may be both writable and executable.
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU guest cases"
    python3 -I kernel/mmu/check.py "$C" build/b01-skip-tlbi/$T/release/tirol-mmu \
        build/b01-keep-alias/$T/release/tirol-mmu --out "$OUT"
fi
echo "CHECK PASS"
