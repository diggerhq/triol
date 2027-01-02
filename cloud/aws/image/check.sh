#!/usr/bin/env bash
# EC04 checks. Usage: cloud/aws/image/check.sh [--host] [out-dir]   (from anywhere)
# Host: unit tests (image builder, pre-upload refusals, ami.py against a local fake aws),
# AZ02 stub + probe build, the image built twice from them and compared byte for byte,
# and independent readers (sgdisk, fsck.fat, mtools) agreeing with the builder.
# Default also boots the raw image under QEMU virt + AAVMF from an NVMe disk and grades
# it with AZ02's grader, plus a blank-disk negative control.
# Never calls AWS. Needs rustup 1.90.0, python3, gdisk, dosfstools, mtools; QEMU and AAVMF
# (Debian: qemu-efi-aarch64, or AAVMF_CODE=...) for the boot.
set -euo pipefail
cd "$(dirname "$0")/../../.."
HOST_ONLY=0
if [ "${1:-}" = "--host" ]; then HOST_ONLY=1; shift; fi
OUT=${1:-build/ec04-evidence}
D=cloud/aws/image
M=kernel/uefi/Cargo.toml
TD=build/ec04
F="--offline --locked"
mkdir -p "$OUT" "$TD"

echo "== host tests"
python3 -I $D/test/test_image.py

echo "== AZ02 inputs (kernel/uefi at $(git log -1 --format=%h -- kernel/uefi 2>/dev/null || echo '?'))"
if ! rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-uefi; then
    rustup target add aarch64-unknown-uefi
fi
cargo build $F --manifest-path $M -p tirol-uefi-probe --target aarch64-unknown-none-softfloat --target-dir $TD/probe
cargo build $F --manifest-path $M -p tirol-uefi-stub --target aarch64-unknown-uefi --target-dir $TD/stub
STUB=$TD/stub/aarch64-unknown-uefi/debug/tirol-uefi-stub.efi
KERNEL=$TD/probe/aarch64-unknown-none-softfloat/debug/tirol-uefi-probe
sha256sum "$STUB" "$KERNEL" | sed "s#$TD/##" > "$OUT/inputs.sha256"

echo "== image, twice"
python3 -I $D/mkimage.py build --stub "$STUB" --kernel "$KERNEL" --out $TD/disk.raw --manifest "$OUT/image.json" >/dev/null
python3 -I $D/mkimage.py build --stub "$STUB" --kernel "$KERNEL" --out $TD/disk2.raw >/dev/null
cmp $TD/disk.raw $TD/disk2.raw
rm $TD/disk2.raw
python3 -I $D/mkimage.py check $TD/disk.raw --manifest "$OUT/image.json" >/dev/null
echo "reproducible: $(sha256sum $TD/disk.raw | cut -c1-64)"

echo "== independent readers"
sgdisk -v $TD/disk.raw > "$OUT/sgdisk.txt"
grep -q "No problems found" "$OUT/sgdisk.txt"
sgdisk -p $TD/disk.raw >> "$OUT/sgdisk.txt"
grep -q "^   1 *2048 .*EF00" "$OUT/sgdisk.txt"
FIRST=$(python3 -I -c 'import json,sys; e=json.load(open(sys.argv[1]))["esp"]; print(e["first_lba"], e["last_lba"]-e["first_lba"]+1)' "$OUT/image.json")
set -- $FIRST
dd if=$TD/disk.raw of=$TD/esp.fat bs=512 skip="$1" count="$2" status=none
fsck.fat -n -v $TD/esp.fat > "$OUT/fsck.txt" 2>&1
grep -q "32 bit entries" "$OUT/fsck.txt"
rm -rf $TD/extract && mkdir $TD/extract
MTOOLS_SKIP_CHECK=1 mcopy -n -i $TD/esp.fat ::/EFI/BOOT/BOOTAA64.EFI ::/TIROL/KERNEL.ELF $TD/extract/
cmp $TD/extract/BOOTAA64.EFI "$STUB"
cmp $TD/extract/KERNEL.ELF "$KERNEL"
rm -f $TD/esp.fat
echo "sgdisk, fsck.fat and mtools agree with the builder"
[ $HOST_ONLY = 1 ] && { echo "EC04 host checks: PASS"; exit 0; }

FW=${AAVMF_CODE:-}
if [ -z "$FW" ]; then
    for c in /usr/share/AAVMF/AAVMF_CODE.fd /usr/share/qemu-efi-aarch64/QEMU_EFI.fd \
             "$(dirname "$(dirname "$(readlink -f "$(command -v qemu-system-aarch64)")")")/share/qemu/edk2-aarch64-code.fd"; do
        [ -f "$c" ] && { FW=$c; break; }
    done
fi
[ -n "$FW" ] && [ -f "$FW" ] || { echo "CHECK FAIL: no AAVMF firmware (install qemu-efi-aarch64 or set AAVMF_CODE)"; exit 1; }
echo "== QEMU + AAVMF, NVMe disk ($FW)"
sha256sum "$FW" >> "$OUT/inputs.sha256"
qemu-system-aarch64 --version | head -1 > "$OUT/qemu-version.txt"
python3 -I $D/boot.py --firmware "$FW" --image $TD/disk.raw --kernel "$KERNEL" --out "$OUT"
echo "EC04 checks: PASS"
