#!/usr/bin/env bash
# AZ04 checks. Usage: kernel/spcr/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, Rust host tests, checker self-tests, guest build.
# --qemu: seven QEMU cases (2 positive, 5 negative) booted through AAVMF and
# AZ02's UEFI stub, as kernel/acpi/check.sh --qemu does, graded by check.py.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3 and, for
# --qemu, the aarch64-unknown-uefi target, qemu-system-aarch64 10+ listing
# virt-8.2, mtools and AAVMF firmware (Debian: qemu-efi-aarch64; or set
# AAVMF_CODE=/path/to/code.fd).
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/az04-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/spcr/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/spcr-host
python3 -I kernel/spcr/test_check.py -v
echo "== guest build"
cargo build $F --manifest-path $M --target $T --target-dir build/spcr
ELF=build/spcr/$T/debug/tirol-spcr-probe

if [ $QEMU_RUN = 1 ]; then
    echo "== AZ02 UEFI stub build"
    rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-uefi \
        || rustup target add aarch64-unknown-uefi
    cargo build $F --manifest-path kernel/uefi/Cargo.toml -p tirol-uefi-stub \
        --target aarch64-unknown-uefi --target-dir build/spcr-stub
    STUB=build/spcr-stub/aarch64-unknown-uefi/debug/tirol-uefi-stub.efi
    FW=${AAVMF_CODE:-}
    if [ -z "$FW" ]; then
        for c in /usr/share/AAVMF/AAVMF_CODE.fd /usr/share/qemu-efi-aarch64/QEMU_EFI.fd \
                 "$(dirname "$(dirname "$(readlink -f "$(command -v qemu-system-aarch64)")")")/share/qemu/edk2-aarch64-code.fd"; do
            [ -f "$c" ] && { FW=$c; break; }
        done
    fi
    [ -n "$FW" ] && [ -f "$FW" ] || { echo "CHECK FAIL: no AAVMF firmware (install qemu-efi-aarch64 or set AAVMF_CODE)"; exit 1; }
    echo "== QEMU cases (AAVMF $FW)"
    sha256sum "$FW" "$STUB" "$ELF" > "$OUT/inputs.sha256"
    qemu-system-aarch64 --version | head -1 > "$OUT/qemu-version.txt"
    python3 -I kernel/spcr/check.py "$ELF" --stub "$STUB" --firmware "$FW" --out "$OUT"
fi
echo "CHECK PASS"
