#!/usr/bin/env bash
# X03 checks. Usage: desktop/shell/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), Rust tests (shell, X01 stub host,
# stale-running mutant), the grader self-test, guest builds (clean and
# stale-running), then check.py over the host simulation.
# --qemu: also boots both guest builds with ramfb, replays the input page at
# 0x41000000, takes a QMP screendump at each checkpoint and grades records and
# pixels; guest frames must equal the host-sim frames.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt,
# python3 and, for --qemu, qemu-system-aarch64 listing virt-8.2 and ramfb.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/x03-evidence}
T=aarch64-unknown-none-softfloat
S=desktop/shell
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
for m in $S/Cargo.toml $S/tests/x01_stub/Cargo.toml $S/guest/Cargo.toml; do
    cargo fmt --manifest-path $m -- --check
done
echo "== clippy"
cargo clippy $F --manifest-path $S/Cargo.toml --all-targets --target-dir build/x03-host -- -D warnings
cargo clippy $F --manifest-path $S/tests/x01_stub/Cargo.toml --all-targets --target-dir build/x03-host -- -D warnings
cargo clippy $F --manifest-path $S/guest/Cargo.toml --release --target $T --target-dir build/x03-guest -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $S/Cargo.toml --target-dir build/x03-host
cargo test $F --manifest-path $S/tests/x01_stub/Cargo.toml --target-dir build/x03-host
cargo test $F --manifest-path $S/tests/x01_stub/Cargo.toml --features stale-running --target-dir build/x03-stale
echo "== host sim builds"
cargo build $F --release --manifest-path $S/tests/x01_stub/Cargo.toml --target-dir build/x03-host
cargo build $F --release --manifest-path $S/tests/x01_stub/Cargo.toml --features stale-running --target-dir build/x03-stale
python3 -I $S/test_check.py build/x03-host/release/x03-sim
echo "== guest builds"
cargo build $F --release --manifest-path $S/guest/Cargo.toml --target $T --target-dir build/x03-guest
cargo build $F --release --manifest-path $S/guest/Cargo.toml --target $T --target-dir build/x03-guest-stale --features stale-running
G=build/x03-guest/$T/release/tirol-shell-guest
GS=build/x03-guest-stale/$T/release/tirol-shell-guest
readelf -h -l -W "$G" > "$OUT/readelf.txt"

ARGS=(--sim build/x03-host/release/x03-sim --sim-stale build/x03-stale/release/x03-sim --out "$OUT")
if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU replay cases"
    ARGS+=(--guest "$G" --guest-stale "$GS")
else
    echo "== host-sim replay cases"
fi
python3 -I $S/check.py "${ARGS[@]}"
LAUNCHER=(build/x03-host/release/x03-sim)
if [ "$QEMU_RUN" = 1 ]; then LAUNCHER+=("$G"); fi
python3 -I "$S/tests/launcher.py" "${LAUNCHER[@]}"
echo "CHECK PASS"
