#!/usr/bin/env bash
# X01 checks. Usage: desktop/compositor/check.sh [--qemu] [out-dir]   (from anywhere)
# --qemu adds the guest cases: the compositor boots as a Tirol guest under QEMU virt
# (A01 boot path, V01 ramfb) and the ramfb screendump must pass the same verdicts.
# fmt, clippy (host with the host adapter, and the core for the bare guest target),
# Rust unit tests, checker self-tests, the libwayland test client, and the readback
# cases: clean must match the expected frame, drop-damage must fail on a stale rectangle.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, python3, a C
# compiler, pkg-config, libwayland-client, wayland-scanner and wayland-protocols
# (Debian: libwayland-dev wayland-protocols pkg-config).
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU=0
if [ "${1:-}" = "--qemu" ]; then QEMU=1; shift; fi
OUT=${1:-build/x01-evidence}
T=aarch64-unknown-none-softfloat
M=desktop/compositor/Cargo.toml
G=desktop/compositor/guest/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
cargo fmt --manifest-path $G -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --features host --target-dir build/x01-host -- -D warnings
cargo clippy $F --manifest-path $M --lib --release --target $T --target-dir build/x01 -- -D warnings
cargo clippy $F --manifest-path $G --release --target $T --target-dir build/x01-guest -- -D warnings
echo "== unit tests"
cargo test $F --manifest-path $M --target-dir build/x01-host
cargo test $F --manifest-path $M --features drop-damage --target-dir build/x01-neg script
python3 -I desktop/compositor/test_check.py -v
echo "== guest-target core (no_std)"
cargo build $F --manifest-path $M --lib --release --target $T --target-dir build/x01
echo "== guest harness builds (clean, drop-damage)"
cargo build $F --manifest-path $G --release --target $T --target-dir build/x01-guest
cargo build $F --manifest-path $G --release --target $T --features drop-damage --target-dir build/x01-guest-neg
echo "== host compositor builds (clean, drop-damage)"
cargo build $F --manifest-path $M --release --features host --target-dir build/x01-host
cargo build $F --manifest-path $M --release --features host,drop-damage --target-dir build/x01-neg
echo "== libwayland test client"
desktop/compositor/client/build.sh build/x01-client
pkg-config --modversion wayland-client | sed 's/^/libwayland-client /'
GUEST=()
if [ $QEMU = 1 ]; then
  qemu-system-aarch64 --version | head -1
  GUEST=(--guest-clean build/x01-guest/$T/release/tirol-compositor-guest
         --guest-negative build/x01-guest-neg/$T/release/tirol-compositor-guest)
fi
echo "== readback cases"
python3 -I desktop/compositor/check.py --client build/x01-client/tirol-wl-test \
    --clean build/x01-host/release/tirol-compositor-host \
    --negative build/x01-neg/release/tirol-compositor-host "${GUEST[@]}" --out "$OUT"
echo "CHECK PASS"
