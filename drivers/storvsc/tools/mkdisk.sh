#!/usr/bin/env bash
# AZ06 test disk: GPT with an EFI System Partition (FAT32) holding \TIROL\KERNEL.ELF (the
# AZ08 path) and \EFI\BOOT\BOOTAA64.EFI, plus a small Linux-type data partition. Built with
# sgdisk, mkfs.fat and mtools, independently of the driver's GPT and FAT code.
# Usage: tools/mkdisk.sh <out-dir>   -> disk.img, disk.json (kernel path, size, sha256)
set -euo pipefail
OUT=$1
mkdir -p "$OUT"
IMG=$OUT/disk.img
ESP=$OUT/esp.img
rm -f "$IMG" "$ESP"
# 80 MiB disk; ESP LBA 2048..141311 (68 MiB, enough clusters for FAT32 at 512 B/cluster).
truncate -s 80M "$IMG"
sgdisk -o -U 5a1e0000-0000-4000-8000-000000000006 \
    -n 1:2048:141311 -t 1:ef00 -c 1:ESP -u 1:5a1e0001-0000-4000-8000-000000000006 \
    -n 2:141312:159743 -t 2:8300 -c 2:data -u 2:5a1e0002-0000-4000-8000-000000000006 "$IMG" > /dev/null
truncate -s $(( (141311 - 2048 + 1) * 512 )) "$ESP"
mkfs.fat -F 32 -s 1 -i 0a2e0006 -n TIROL "$ESP" > /dev/null
python3 -I - "$OUT" <<'P'
import hashlib, sys
out = sys.argv[1]
# Deterministic stand-in kernel: 300000 bytes of SHA-256 counter stream.
data = b''.join(hashlib.sha256(b'tirol-az06-kernel-%d' % i).digest() for i in range(9375))
assert len(data) == 300000
open(out + '/KERNEL.ELF', 'wb').write(data)
open(out + '/BOOTAA64.EFI', 'wb').write(b'AZ06 placeholder, not executable\n')
P
export MTOOLS_SKIP_CHECK=1
mmd -i "$ESP" ::/TIROL ::/EFI ::/EFI/BOOT
mcopy -i "$ESP" "$OUT/KERNEL.ELF" ::/TIROL/KERNEL.ELF
mcopy -i "$ESP" "$OUT/BOOTAA64.EFI" ::/EFI/BOOT/BOOTAA64.EFI
dd if="$ESP" of="$IMG" bs=512 seek=2048 conv=notrunc status=none
rm -f "$ESP" "$OUT/BOOTAA64.EFI"
# Read back with the independent tools before the driver sees it.
sgdisk -v "$IMG" | grep -q 'No problems found'
[ "$(sgdisk -p "$IMG" | grep -cE '^ +[12] +')" = 2 ] || { echo 'mkdisk: partitions missing'; exit 1; }
sgdisk -i 1 "$IMG" | grep -q 'C12A7328-F81F-11D2-BA4B-00A0C93EC93B'
mtype -i "$IMG@@$((2048 * 512))" ::/TIROL/KERNEL.ELF | cmp - "$OUT/KERNEL.ELF"
python3 -I - "$OUT" <<'P'
import hashlib, json, sys
out = sys.argv[1]
k = open(out + '/KERNEL.ELF', 'rb').read()
json.dump({"v": 0, "image": "disk.img", "block": 512, "esp_first_lba": 2048, "esp_last_lba": 141311,
           "path": "TIROL/KERNEL.ELF", "size": len(k), "sha256": hashlib.sha256(k).hexdigest()},
          open(out + '/disk.json', 'w'), indent=1)
print(f"AZ06 disk {out}/disk.img kernel size {len(k)} sha256 {hashlib.sha256(k).hexdigest()}")
P
