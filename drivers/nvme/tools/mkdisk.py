#!/usr/bin/env python3
"""EC02 disk images: a GPT disk with a FAT32 EFI system partition and a scratch partition.

Usage: mkdisk.py <out.img> --kernel <elf> --hello <txt> [--fault NAME] [--json <out.json>]

The ESP holds /TIROL/KERNEL.ELF (the guest binary itself), /TIROL/HELLO.TXT and
/TIROL/MANIFEST.TXT ("<sha256> <size> <path>" per line). Output is a pure function of the
inputs: fixed GUIDs, volume id, timestamps and cluster order.

Faults (negative controls):
  gpt-crc      one byte of the primary GPT header changed, CRC left as it was
  truncate     image cut to 3/4: the backup GPT header lies past the end of the disk
  short-chain  KERNEL.ELF's cluster chain ends halfway; its directory size is unchanged
  corrupt-data one byte of KERNEL.ELF's data flipped after the manifest was written
"""
import argparse
import hashlib
import json
import struct
import sys
import zlib

SECTOR = 512
DISK_SECTORS = 48 * 2048  # 48 MiB
ESP_FIRST = 2048
ESP_SECTORS = 40 * 2048  # 40 MiB: FAT32 needs at least 65525 clusters
SCRATCH_FIRST = ESP_FIRST + ESP_SECTORS
SCRATCH_SECTORS = 2048
ENTRIES = 128
ENTRY_SIZE = 128
FAULTS = ("none", "gpt-crc", "truncate", "short-chain", "corrupt-data")


def guid(s):
    """Text GUID to on-disk (mixed-endian) bytes."""
    h = s.replace("-", "")
    b = bytes.fromhex(h)
    return b[0:4][::-1] + b[4:6][::-1] + b[6:8][::-1] + b[8:]


ESP_TYPE = guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
SCRATCH_TYPE = guid("5a1c7e02-0d15-4c0a-8e02-736372617463")
DISK_GUID = guid("7e02ec02-0000-4000-8000-7469726f6c00")
ESP_GUID = guid("7e02ec02-0001-4000-8000-7469726f6c01")
SCRATCH_GUID = guid("7e02ec02-0002-4000-8000-7469726f6c02")


def short(name):
    base, _, ext = name.partition(".")
    assert 1 <= len(base) <= 8 and len(ext) <= 3, name
    return (base.upper().ljust(8) + ext.upper().ljust(3)).encode()


def dirent(name11, attr, cluster, size):
    # Fixed timestamp 2027-01-01 00:00:00: date ((2027-1980)<<9)|(1<<5)|1, time 0.
    date = ((2027 - 1980) << 9) | (1 << 5) | 1
    return struct.pack("<11sBBBHHHHHHHI", name11, attr, 0, 0, 0, date, date,
                       cluster >> 16, 0, date, cluster & 0xFFFF, size)


class Fat32:
    def __init__(self, sectors):
        self.total = sectors
        self.reserved = 32
        f = 1
        while True:
            clusters = sectors - self.reserved - 2 * f
            need = -(-((clusters + 2) * 4) // SECTOR)
            if need <= f:
                break
            f = need
        self.fatsz = f
        self.clusters = clusters
        assert clusters >= 65525, clusters
        self.data_start = self.reserved + 2 * f
        self.fat = [0] * (clusters + 2)
        self.fat[0], self.fat[1] = 0x0FFFFFF8, 0x0FFFFFFF
        self.data = {}  # cluster -> bytes
        self.next = 2

    def alloc(self, payload):
        n = max(1, -(-len(payload) // SECTOR))
        first = self.next
        for i in range(n):
            c = first + i
            self.fat[c] = c + 1 if i + 1 < n else 0x0FFFFFFF
            self.data[c] = payload[i * SECTOR:(i + 1) * SECTOR].ljust(SECTOR, b"\0")
        self.next += n
        return first, n

    def image(self):
        img = bytearray(self.total * SECTOR)
        bs = bytearray(SECTOR)
        bs[0:3] = b"\xEB\x58\x90"
        bs[3:11] = b"TIROL   "
        struct.pack_into("<HBHBHHBHHHII", bs, 11, SECTOR, 1, self.reserved, 2, 0, 0, 0xF8, 0,
                         32, 64, ESP_FIRST, self.total)
        struct.pack_into("<IHHIHH", bs, 36, self.fatsz, 0, 0, 2, 1, 6)
        struct.pack_into("<BBBI11s8s", bs, 64, 0x80, 0, 0x29, 0x7E02EC02, b"TIROL ESP  ", b"FAT32   ")
        bs[510:512] = b"\x55\xAA"
        fsinfo = bytearray(SECTOR)
        struct.pack_into("<I", fsinfo, 0, 0x41615252)
        struct.pack_into("<III", fsinfo, 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
        struct.pack_into("<I", fsinfo, 508, 0xAA550000)
        for base in (0, 6):
            img[(base) * SECTOR:(base + 1) * SECTOR] = bs
            img[(base + 1) * SECTOR:(base + 2) * SECTOR] = fsinfo
        fat = bytearray(self.fatsz * SECTOR)
        for i, v in enumerate(self.fat):
            struct.pack_into("<I", fat, 4 * i, v)
        for k in range(2):
            o = (self.reserved + k * self.fatsz) * SECTOR
            img[o:o + len(fat)] = fat
        for c, b in self.data.items():
            o = (self.data_start + c - 2) * SECTOR
            img[o:o + SECTOR] = b
        return img


def gpt_header(my, alt, entries_lba, crc_entries, total):
    h = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x00010000, 92, 0, 0, my, alt, 34,
                    total - 34, DISK_GUID, entries_lba, ENTRIES, ENTRY_SIZE, crc_entries)
    crc = zlib.crc32(h) & 0xFFFFFFFF
    h = h[:16] + struct.pack("<I", crc) + h[20:]
    return h.ljust(SECTOR, b"\0")


def part_entry(tguid, uguid, first, last, name):
    n = name.encode("utf-16-le").ljust(72, b"\0")
    return struct.pack("<16s16sQQQ72s", tguid, uguid, first, last, 0, n)


def build(kernel, hello, fault="none"):
    assert fault in FAULTS, fault
    files = [("KERNEL.ELF", kernel), ("HELLO.TXT", hello)]
    man = "".join(f"{hashlib.sha256(b).hexdigest()} {len(b)} /TIROL/{n}\n" for n, b in files).encode()
    files.append(("MANIFEST.TXT", man))

    fs = Fat32(ESP_SECTORS)
    root_c, _ = fs.alloc(b"")  # cluster 2, filled below
    tirol_c, _ = fs.alloc(b"")
    placed = {}
    for n, b in files:
        placed[n] = fs.alloc(b)
    root = dirent(b"TIROL ESP  ", 0x08, 0, 0) + dirent(short("TIROL"), 0x10, tirol_c, 0)
    tdir = dirent(b".          ", 0x10, tirol_c, 0) + dirent(b"..         ", 0x10, 0, 0)
    for n, b in files:
        tdir += dirent(short(n), 0x20, placed[n][0], len(b))
    fs.data[root_c] = root.ljust(SECTOR, b"\0")
    fs.data[tirol_c] = tdir.ljust(SECTOR, b"\0")
    if fault == "short-chain":
        first, count = placed["KERNEL.ELF"]
        fs.fat[first + count // 2] = 0x0FFFFFFF
    esp = fs.image()
    if fault == "corrupt-data":
        first, count = placed["KERNEL.ELF"]
        o = (fs.data_start + first - 2 + count // 2) * SECTOR + 7
        esp[o] ^= 0x01

    total = DISK_SECTORS
    img = bytearray(total * SECTOR)
    # Protective MBR.
    mbr = bytearray(SECTOR)
    struct.pack_into("<BBBBBBBBII", mbr, 446, 0, 0, 2, 0, 0xEE, 0xFF, 0xFF, 0xFF, 1,
                     min(total - 1, 0xFFFFFFFF))
    mbr[510:512] = b"\x55\xAA"
    img[0:SECTOR] = mbr
    ents = bytearray(ENTRIES * ENTRY_SIZE)
    ents[0:128] = part_entry(ESP_TYPE, ESP_GUID, ESP_FIRST, ESP_FIRST + ESP_SECTORS - 1, "EFI system")
    ents[128:256] = part_entry(SCRATCH_TYPE, SCRATCH_GUID, SCRATCH_FIRST,
                               SCRATCH_FIRST + SCRATCH_SECTORS - 1, "tirol scratch")
    ecrc = zlib.crc32(ents) & 0xFFFFFFFF
    img[SECTOR:2 * SECTOR] = gpt_header(1, total - 1, 2, ecrc, total)
    img[2 * SECTOR:2 * SECTOR + len(ents)] = ents
    img[(total - 33) * SECTOR:(total - 1) * SECTOR] = ents
    img[(total - 1) * SECTOR:] = gpt_header(total - 1, 1, total - 33, ecrc, total)
    img[ESP_FIRST * SECTOR:ESP_FIRST * SECTOR + len(esp)] = esp
    if fault == "gpt-crc":
        img[SECTOR + 56] ^= 0xFF  # disk GUID byte
    if fault == "truncate":
        img = img[: len(img) * 3 // 4]
    meta = {
        "fault": fault,
        "sector": SECTOR,
        "esp": [ESP_FIRST, ESP_FIRST + ESP_SECTORS - 1],
        "scratch": [SCRATCH_FIRST, SCRATCH_FIRST + SCRATCH_SECTORS - 1],
        "files": {f"/TIROL/{n}": {"size": len(b), "sha256": hashlib.sha256(b).hexdigest()}
                  for n, b in files},
    }
    return bytes(img), meta


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--kernel", required=True)
    ap.add_argument("--hello", required=True)
    ap.add_argument("--fault", default="none", choices=FAULTS)
    ap.add_argument("--json")
    a = ap.parse_args()
    img, meta = build(open(a.kernel, "rb").read(), open(a.hello, "rb").read(), a.fault)
    with open(a.out, "wb") as f:
        f.write(img)
    meta["image_sha256"] = hashlib.sha256(img).hexdigest()
    if a.json:
        with open(a.json, "w") as f:
            json.dump(meta, f, indent=1, sort_keys=True)
    print(json.dumps({"image": a.out, "sha256": meta["image_sha256"], "fault": a.fault}))


if __name__ == "__main__":
    sys.exit(main())
