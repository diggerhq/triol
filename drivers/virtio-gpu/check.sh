#!/usr/bin/env bash
# M01 checks. Usage: drivers/virtio-gpu/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), Rust host tests (fake device over the real ring),
# guest builds, readelf W+X check.
# --qemu: QEMU cases mmio-2d, pci-2d and venus (check.py), then the wrong-stride negative build,
# whose 2D cases must fail on the host framebuffer readback.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3;
# for --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2, and for the venus case
# virtio-gpu-gl-pci with Venus (virglrenderer), a Vulkan driver (lavapipe) and xvfb-run.
# M1_CASES=mmio-2d,pci-2d limits the positive cases.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/m01-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/virtio-gpu/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/m01-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/m01 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/m01-host
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --target-dir build/m01
cargo build $F --manifest-path $M --release --target $T --target-dir build/m01-ws --features wrong-stride
C=build/m01/$T/release/tirol-virtio-gpu
readelf -h -l -W "$C" > "$OUT/readelf.txt"
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU cases"
    python3 -I drivers/virtio-gpu/check.py "$C" --out "$OUT"
    if [[ ",${M1_CASES:-mmio-2d,pci-2d,venus}," == *,venus,* ]]; then
        echo "== negative control: signal six instead of seven"
        cargo build $F --manifest-path $M --release --target $T --target-dir build/m01-signal --features wrong-signal
        rm -f "$OUT/neg-signal/"{serial,qemu-trace}-venus.txt
        if python3 -I drivers/virtio-gpu/check.py build/m01-signal/$T/release/tirol-virtio-gpu \
            --cases venus --out "$OUT/neg-signal" > "$OUT/neg-signal.log" 2>&1; then
            echo "CHECK FAIL: wrong timeline counter accepted"; exit 1
        fi
        grep -Fx 'M1 FAIL venus_version Unexpected(6)' "$OUT/neg-signal/serial-venus.txt"
        grep -Fx 'virtio_gpu_cmd_ctx_submit ctx 0x1, size 232' "$OUT/neg-signal/qemu-trace-venus.txt"
        echo "== negative control: same submission without GENERATE_REPLY"
        cargo build $F --manifest-path $M --release --target $T --target-dir build/m01-no-reply --features no-version-reply
        rm -f "$OUT/neg-no-reply/"{serial,qemu-trace}-venus.txt
        if python3 -I drivers/virtio-gpu/check.py build/m01-no-reply/$T/release/tirol-virtio-gpu \
            --cases venus --out "$OUT/neg-no-reply" > "$OUT/neg-no-reply.log" 2>&1; then
            echo "CHECK FAIL: missing version reply accepted"; exit 1
        fi
        grep -Fx 'M1 FAIL venus_version Timeout' "$OUT/neg-no-reply/serial-venus.txt"
        grep -Fx 'virtio_gpu_cmd_ctx_submit ctx 0x1, size 52' "$OUT/neg-no-reply/qemu-trace-venus.txt"
    fi
    echo "== negative control: wrong-stride must fail the readback"
    if M1_CASES=mmio-2d,pci-2d python3 -I drivers/virtio-gpu/check.py build/m01-ws/$T/release/tirol-virtio-gpu \
        --out "$OUT/neg-wrong-stride" > "$OUT/neg-wrong-stride.log" 2>&1; then
        echo "CHECK FAIL: a sheared scanout passes the readback"; exit 1
    fi
    cat "$OUT/neg-wrong-stride.log"
    for c in mmio-2d pci-2d; do
        grep -q "^FAIL $c: readback: " "$OUT/neg-wrong-stride.log" || { echo "CHECK FAIL: $c not caught by readback"; exit 1; }
    done
    echo "negative control failed as required"
fi
echo "CHECK PASS"
