#!/usr/bin/env bash
# AZ02 checks. Usage: kernel/uefi/check.sh [--host] [out-dir]   (from anywhere)
# Host: fmt, handoff unit tests, checker self-test, stub (aarch64-unknown-uefi, four builds)
# and probe (aarch64-unknown-none-softfloat) builds.
# Default also boots QEMU virt + AAVMF from a FAT ESP: two positive RAM sizes and three
# negative controls (skip ExitBootServices, stale map key, stale map).
# Needs rustup 1.90.0, qemu-system-aarch64 (virt-8.2), mtools, python3 and AAVMF firmware
# (Debian: qemu-efi-aarch64; or set AAVMF_CODE=/path/to/code.fd).
set -euo pipefail
cd "$(dirname "$0")/../.."
HOST_ONLY=0
if [ "${1:-}" = "--host" ]; then HOST_ONLY=1; shift; fi
OUT=${1:-build/az02-evidence}
D=kernel/uefi
M=$D/Cargo.toml
TD=build/az02
F="--offline --locked"
mkdir -p "$OUT"

if ! rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-uefi; then
    echo "== adding rust target aarch64-unknown-uefi"
    rustup target add aarch64-unknown-uefi
fi

echo "== fmt"
cargo fmt --manifest-path $M --all -- --check
echo "== host tests"
cargo test $F --manifest-path $M -p tirol-uefi-handoff --target-dir $TD/host
python3 -I $D/test_check.py -v
echo "== guest builds"
cargo build $F --manifest-path $M -p tirol-uefi-probe --target aarch64-unknown-none-softfloat --target-dir $TD/probe
cargo build $F --manifest-path $M -p tirol-uefi-stub --target aarch64-unknown-uefi --target-dir $TD/stub
NEG=()
for n in skip-ebs stale-key stale-map; do
    cargo build $F --manifest-path $M -p tirol-uefi-stub --target aarch64-unknown-uefi \
        --target-dir $TD/neg-$n --features neg-$n
    NEG+=(--neg "$n=$TD/neg-$n/aarch64-unknown-uefi/debug/tirol-uefi-stub.efi")
done
PROBE=$TD/probe/aarch64-unknown-none-softfloat/debug/tirol-uefi-probe
STUB=$TD/stub/aarch64-unknown-uefi/debug/tirol-uefi-stub.efi
# The stub must be a PE32+ AArch64 EFI application (machine 0xaa64, subsystem 10).
python3 -I - "$STUB" <<'EOF'
import struct, sys
b = open(sys.argv[1], "rb").read()
pe, = struct.unpack_from("<I", b, 0x3c)
assert b[:2] == b"MZ" and b[pe:pe + 4] == b"PE\0\0", "not PE"
machine, = struct.unpack_from("<H", b, pe + 4)
magic, = struct.unpack_from("<H", b, pe + 24)
subsystem, = struct.unpack_from("<H", b, pe + 24 + 68)
assert (machine, magic, subsystem) == (0xaa64, 0x20b, 10), (hex(machine), hex(magic), subsystem)
print(f"stub: PE32+ machine=0x{machine:x} subsystem={subsystem} ({len(b)} bytes)")
EOF
[ $HOST_ONLY = 1 ] && { echo "AZ02 host checks: PASS"; exit 0; }

FW=${AAVMF_CODE:-}
if [ -z "$FW" ]; then
    for c in /usr/share/AAVMF/AAVMF_CODE.fd /usr/share/qemu-efi-aarch64/QEMU_EFI.fd \
             "$(dirname "$(dirname "$(readlink -f "$(command -v qemu-system-aarch64)")")")/share/qemu/edk2-aarch64-code.fd"; do
        [ -f "$c" ] && { FW=$c; break; }
    done
fi
[ -n "$FW" ] && [ -f "$FW" ] || { echo "CHECK FAIL: no AAVMF firmware (install qemu-efi-aarch64 or set AAVMF_CODE)"; exit 1; }
echo "== QEMU + AAVMF ($FW)"
sha256sum "$FW" "$STUB" "$PROBE" > "$OUT/inputs.sha256"
qemu-system-aarch64 --version | head -1 > "$OUT/qemu-version.txt"
python3 -I $D/check.py --firmware "$FW" --probe "$PROBE" --stub "$STUB" "${NEG[@]}" --out "$OUT"
echo "AZ02 checks: PASS"
