#!/usr/bin/env bash
# AZ06 checks. Usage: drivers/storvsc/check.sh [--qemu] [out-dir]   (from anywhere; QEMU always runs,
# --qemu is accepted for the CI row convention)
# fmt, clippy (host and guest), test disk built with sgdisk/mkfs.fat/mtools, 27 host tests
# (driver against the storvsp host model, GPT/FAT32 on the disk), two negative-control builds
# that must fail exactly their tests, guest build and W+X check, then three QEMU runs:
# the positive graded against vectors/qemu-positive.expected and the disk manifest, a
# corrupted GPT that must be refused, and a changed kernel byte whose digest must not match.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3,
# sgdisk (gdisk), mkfs.fat (dosfstools), mtools, qemu-system-aarch64 >= 8.2 with virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ "${1:-}" = "--qemu" ] && shift
OUT=${1:-build/az06-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/storvsc/Cargo.toml
F="--offline --locked"
DISK=build/az06-disk
mkdir -p "$OUT"
fail() { echo "CHECK FAIL: $*"; exit 1; }

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/az06-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/az06 -- -D warnings

echo "== test disk (sgdisk, mkfs.fat, mtools)"
rm -rf "$DISK"
drivers/storvsc/tools/mkdisk.sh "$DISK" | tee "$OUT/disk.txt"
cp "$DISK/disk.json" "$OUT/disk.json"
export AZ06_DISK_DIR=$PWD/$DISK

echo "== host tests (driver against the storvsp model)"
cargo test $F --manifest-path $M --target-dir build/az06-host -- --test-threads=1 2>&1 | tee "$OUT/host-tests.log"
grep -q "test result: ok. 27 passed" "$OUT/host-tests.log" || fail "expected 27 host tests"
cargo test $F --manifest-path $M --target-dir build/az06-host --test host positive_gpt_and_kernel_checksum \
    -- --nocapture 2>&1 | grep '^STORVSC ' | tee "$OUT/model-positive.txt"
grep -q "sha256 $(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["sha256"])' "$DISK/disk.json")\$" \
    "$OUT/model-positive.txt" || fail "model positive digest differs from the disk manifest"

neg() { # feature, test names that must fail (and only they)
    local feat=$1; shift
    echo "== negative control: $feat must fail $*"
    if cargo test $F --manifest-path $M --target-dir build/az06-host --features "$feat" \
        -- --test-threads=1 > "$OUT/neg-$feat.log" 2>&1; then
        fail "tests pass with $feat"
    fi
    local failed
    failed=$(sed -n '/^failures:$/,/^test result/p' "$OUT/neg-$feat.log" | grep -E '^    [a-z_]+$' | sort -u | tr -d ' ' | tr '\n' ' ')
    [ "$failed" = "$* " ] || fail "$feat failed [$failed], want [$* ]"
    echo "failed as required: $failed"
}
neg no-id-check negative_stray_completion_rejected_then_real_accepted negative_stray_only_times_out
neg no-length-check negative_short_read_is_error negative_short_write_is_error

echo "== guest build"
cargo build $F --manifest-path $M --release --target $T --target-dir build/az06
B=build/az06/$T/release/tirol-storvsc
READELF=$(command -v readelf || command -v llvm-readelf)
"$READELF" -lW "$B" > "$OUT/readelf.txt"
if grep -E '^\s+LOAD' "$OUT/readelf.txt" | grep -q 'RWE'; then fail "W+X load segment"; fi

qemu() { # image, transcript
    timeout 120 qemu-system-aarch64 -M virt-8.2 -cpu cortex-a72 -accel tcg -m 256 -smp 1 \
        -nodefaults -nographic -monitor none -serial stdio -nic none \
        -global virtio-mmio.force-legacy=false \
        -drive file="$1",format=raw,if=none,id=d0,readonly=on -device virtio-blk-device,drive=d0 \
        -kernel "$B" > "$2.serial" 2>&1 || fail "QEMU exit $? on $1"
    tr -d '\r' < "$2.serial" | grep -E '^(STORVSC|T0) ' > "$2" || true
}
digest() { sed -n 's/^STORVSC FILE .* sha256 \([0-9a-f]\{64\}\)$/\1/p' "$1"; }
WANT=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["sha256"])' "$DISK/disk.json")

echo "== QEMU positive: GPT, ESP, TIROL/KERNEL.ELF digest on target"
qemu "$DISK/disk.img" "$OUT/qemu-positive.lines"
diff -u drivers/storvsc/vectors/qemu-positive.expected "$OUT/qemu-positive.lines" \
    || fail "QEMU transcript differs from vectors/qemu-positive.expected"
[ "$(digest "$OUT/qemu-positive.lines")" = "$WANT" ] || fail "guest digest differs from the disk manifest"
echo "guest digest matches the build: $WANT"

echo "== QEMU negative: GPT header CRC broken"
cp "$DISK/disk.img" "$DISK/bad-gpt.img"
python3 -I - "$DISK/bad-gpt.img" <<'P'
import sys
f = open(sys.argv[1], 'r+b'); f.seek(512 + 40); b = f.read(1); f.seek(512 + 40); f.write(bytes([b[0] ^ 1]))
P
qemu "$DISK/bad-gpt.img" "$OUT/qemu-bad-gpt.lines"
grep -qx 'STORVSC ERR corrupt Corrupt("gpt: header crc")' "$OUT/qemu-bad-gpt.lines" || fail "bad GPT not refused"
! grep -q '^STORVSC FILE' "$OUT/qemu-bad-gpt.lines" || fail "file read from a bad GPT"
echo "refused: $(grep '^STORVSC ERR' "$OUT/qemu-bad-gpt.lines")"

echo "== QEMU negative: one kernel byte changed on disk"
cp "$DISK/disk.img" "$DISK/bad-kernel.img"
python3 -I - "$DISK/bad-kernel.img" "$DISK/KERNEL.ELF" <<'P'
import sys
img = open(sys.argv[1], 'rb').read(); k = open(sys.argv[2], 'rb').read()
at = img.find(k[:4096]); assert at > 0 and img.find(k[:4096], at + 1) < 0
f = open(sys.argv[1], 'r+b'); f.seek(at + 1000); f.write(bytes([img[at + 1000] ^ 0x40]))
P
qemu "$DISK/bad-kernel.img" "$OUT/qemu-bad-kernel.lines"
GOT=$(digest "$OUT/qemu-bad-kernel.lines")
[ -n "$GOT" ] || fail "no digest from the changed image"
[ "$GOT" != "$WANT" ] || fail "changed kernel still matches the build digest"
echo "mismatch detected: $GOT != $WANT"
rm -f "$DISK/bad-gpt.img" "$DISK/bad-kernel.img"
echo "CHECK PASS"
