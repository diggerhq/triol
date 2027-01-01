#!/usr/bin/env bash
# X01-1 checks. Usage: desktop/readback/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: grader unit tests (fake QEMU for the protocol), fmt and clippy of the guest, guest
# builds (clean and stale-rect).
# --qemu: boots the clean guest on virtio-gpu-pci and virtio-gpu-device and grades three
# checkpoints each (must pass); boots the stale-rect guest, which must fail at `focus` with a
# report naming window-a at 16,32 128x96 as stale from `desktop`.
# Needs python3 >= 3.10, rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy and rustfmt;
# for --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2 with virtio-gpu (Debian qemu-system-arm).
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/x011-evidence}
T=aarch64-unknown-none-softfloat
D=desktop/readback
M=$D/guest/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== grader tests"
python3 -I $D/test_readback.py
echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/x011 -- -D warnings
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/x011
cargo build $F --manifest-path $M --release --target $T --target-dir build/x011-stale --features stale-rect
G=build/x011/$T/release/tirol-readback-guest
S=build/x011-stale/$T/release/tirol-readback-guest

if [ $QEMU_RUN = 1 ]; then
    rm -f "$OUT"/report-*.json
    echo "== positive: known rectangles through M01, read back at each checkpoint"
    for c in pci mmio; do
        python3 -I $D/readback.py run --elf $G --spec $D/vectors/rects.json --out "$OUT" --case $c
    done
    echo "== negative control: one stale rectangle must fail and be named"
    if python3 -I $D/readback.py run --elf $S --spec $D/vectors/rects.json --out "$OUT" --case pci --tag neg-stale-pci; then
        echo "CHECK FAIL: a stale rectangle passes the readback"; exit 1
    fi
    python3 -I - "$OUT/report-neg-stale-pci.json" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
c = {x["checkpoint"]: x for x in r["checkpoints"]}
assert r["protocol"] == "ok", r.get("why")
assert c["desktop"]["verdict"] == "pass", "stale build must match before the stale step"
f = c["focus"]["first"]
assert c["focus"]["verdict"] == "fail" and f is not None, "focus must fail"
assert f["element"] == "window-a", f
assert f["rect"] == {"x": 16, "y": 32, "w": 128, "h": 96}, f
assert f["stale_from"] == {"checkpoint": "desktop", "element": "window-a"}, f
assert c["focus"]["by_element"] == {"window-a": 128 * 96}, c["focus"]["by_element"]
print("negative control failed as required:", c["focus"]["why"])
PY
fi
echo "CHECK PASS"
