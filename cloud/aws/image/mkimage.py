#!/usr/bin/env python3
"""EC04 image: a reproducible raw GPT disk with one FAT32 EFI System Partition.

    mkimage.py build --stub BOOTAA64.EFI --kernel KERNEL.ELF --out disk.raw [--manifest M.json]
    mkimage.py check disk.raw [--manifest M.json]

The ESP holds the AZ02 stub at \\EFI\\BOOT\\BOOTAA64.EFI (the UEFI removable-media path
for AArch64) and the kernel at \\TIROL\\KERNEL.ELF (the path the stub loads). Everything
in the image is a function of the two input files and the fixed layout below: GUIDs and
the volume id are derived from the inputs' SHA-256, timestamps are the FAT epoch, and
there is no host state (no mtools, mkfs or clock), so the same inputs give the same bytes.

`check` re-reads an image from its bytes alone (GPT headers and CRCs, the ESP, FAT32,
the two files) and refuses it unless the stub is a PE32+ AArch64 EFI application and the
kernel an ELF64 AArch64 executable. `build` checks its inputs first and its output last;
the upload script (ami.py) runs `check` again before anything leaves the machine.

Sources: UEFI 2.10 §5.2-5.3 (protective MBR, GPT), §13.3 (ESP, FAT, removable-media
path); Microsoft FAT32 File System Specification 1.03 (BPB, FSInfo, directory entries);
PE/COFF specification (machine 0xaa64, subsystem 10); ELF-64 (EM_AARCH64 183).
Standard library only. Original code.
"""
import argparse
import hashlib
import json
import struct
import sys
import uuid
import zlib
from pathlib import Path

SECTOR = 512
MIB = 1 << 20
DISK_MIB = 64            # EBS rounds the imported snapshot up to 1 GiB
ESP_FIRST = 2048         # 1 MiB aligned
ENTRIES = 128
ENTRY_SIZE = 128
ENTRY_SECTORS = ENTRIES * ENTRY_SIZE // SECTOR   # 32
RESERVED = 32            # FAT32 reserved sectors: boot 0, FSInfo 1, backup boot 6, FSInfo 7
NUM_FATS = 2
ESP_TYPE = uuid.UUID("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
EOC = 0x0FFFFFFF
FAT_EPOCH = (0x0021, 0x0000)   # 1980-01-01 00:00:00 (date, time)
STUB_PATH = ("EFI", "BOOT", "BOOTAA64.EFI")
KERNEL_PATH = ("TIROL", "KERNEL.ELF")
LABEL = b"TIROLESP   "
MAX_INPUT = 16 * MIB


class Refused(Exception):
    """The image or an input fails a check; nothing may be uploaded."""


# ---------------------------------------------------------------- input checks

def check_stub(b: bytes):
    """PE32+ EFI application for AArch64: machine 0xaa64, magic 0x20b, subsystem 10."""
    if len(b) < 0x40 or b[:2] != b"MZ":
        raise Refused("stub: not a PE image (no MZ)")
    pe, = struct.unpack_from("<I", b, 0x3C)
    if pe + 24 + 70 > len(b) or b[pe:pe + 4] != b"PE\0\0":
        raise Refused("stub: not a PE image (no PE signature)")
    machine, = struct.unpack_from("<H", b, pe + 4)
    magic, = struct.unpack_from("<H", b, pe + 24)
    subsystem, = struct.unpack_from("<H", b, pe + 24 + 68)
    if machine != 0xAA64:
        raise Refused(f"stub: PE machine 0x{machine:x} is not arm64 (0xaa64)")
    if magic != 0x20B:
        raise Refused(f"stub: optional header magic 0x{magic:x} is not PE32+")
    if subsystem != 10:
        raise Refused(f"stub: subsystem {subsystem} is not an EFI application (10)")
    return {"machine": "0xaa64", "subsystem": subsystem}


def check_kernel(b: bytes):
    """ELF64 little-endian AArch64 executable with at least one PT_LOAD."""
    if len(b) < 64 or b[:4] != b"\x7fELF":
        raise Refused("kernel: not an ELF file")
    if b[4] != 2 or b[5] != 1:
        raise Refused("kernel: not ELF64 little-endian")
    e_type, e_machine = struct.unpack_from("<HH", b, 16)
    if e_machine != 183:
        raise Refused(f"kernel: e_machine {e_machine} is not AArch64 (183)")
    if e_type != 2:
        raise Refused(f"kernel: e_type {e_type} is not ET_EXEC")
    phoff, = struct.unpack_from("<Q", b, 32)
    phentsize, phnum = struct.unpack_from("<HH", b, 54)
    if phentsize < 56 or phnum == 0 or phoff + phnum * phentsize > len(b):
        raise Refused("kernel: bad program header table")
    loads = sum(1 for i in range(phnum)
                if struct.unpack_from("<I", b, phoff + i * phentsize)[0] == 1)
    if not loads:
        raise Refused("kernel: no PT_LOAD segment")
    return {"e_machine": 183, "pt_load": loads}


# ---------------------------------------------------------------- layout

def layout(disk_sectors: int):
    last = disk_sectors - 1
    first_usable = 2 + ENTRY_SECTORS
    last_usable = last - ENTRY_SECTORS - 1
    esp_last = (last_usable + 1) // 2048 * 2048 - 1
    esp_sectors = esp_last - ESP_FIRST + 1
    # FAT32 with one 512-byte sector per cluster; iterate the FAT size to a fixed point.
    fat = 1
    while True:
        clusters = esp_sectors - RESERVED - NUM_FATS * fat
        need = -(-(clusters + 2) * 4 // SECTOR)
        if need <= fat:
            break
        fat = need
    if clusters < 65525:
        raise Refused(f"ESP too small for FAT32 ({clusters} clusters)")
    return {"last": last, "first_usable": first_usable, "last_usable": last_usable,
            "esp_first": ESP_FIRST, "esp_last": esp_last, "esp_sectors": esp_sectors,
            "fat_sectors": fat, "clusters": clusters}


def derived_uuid(seed: bytes, what: str) -> uuid.UUID:
    return uuid.UUID(bytes=hashlib.sha256(b"tirol-ec04/" + what.encode() + b"/" + seed)
                     .digest()[:16], version=4)


# ---------------------------------------------------------------- FAT32 writer

def dirent(name: bytes, attr: int, cluster: int, size: int) -> bytes:
    assert len(name) == 11
    date, time = FAT_EPOCH
    return struct.pack("<11sBBBHHHHHHHI", name, attr, 0, 0, time, date, date,
                       cluster >> 16, time, date, cluster & 0xFFFF, size)


def short(name: str) -> bytes:
    base, _, ext = name.partition(".")
    assert base.isupper() and len(base) <= 8 and len(ext) <= 3
    return (base.ljust(8) + ext.ljust(3)).encode()


def build_fat32(lay, files, volid: int) -> bytes:
    """A FAT32 volume of lay['esp_sectors'] with `files` {(dir, ..., name): bytes}."""
    fat_sec, nclus = lay["fat_sectors"], lay["clusters"]
    vol = bytearray(lay["esp_sectors"] * SECTOR)
    fat = [0] * (nclus + 2)
    fat[0], fat[1] = 0x0FFFFFF8, EOC
    data_start = RESERVED + NUM_FATS * fat_sec
    nxt = [2]

    def alloc(nbytes):
        n = max(1, -(-nbytes // SECTOR))
        first = nxt[0]
        if first + n > nclus + 2:
            raise Refused("ESP full")
        for c in range(first, first + n - 1):
            fat[c] = c + 1
        fat[first + n - 1] = EOC
        nxt[0] += n
        return first

    def put(cluster, data):
        off = (data_start + cluster - 2) * SECTOR
        vol[off:off + len(data)] = data

    # Directory tree: each directory fits in one cluster (at most 16 entries).
    tree = {}
    for path in files:
        node = tree
        for d in path[:-1]:
            node = node.setdefault(d, {})
    root = alloc(SECTOR)

    def write_dir(node, prefix, cluster, parent):
        entries = []
        if parent is None:
            entries.append(dirent(LABEL, 0x08, 0, 0))
        else:
            entries.append(dirent(b".          ", 0x10, cluster, 0))
            entries.append(dirent(b"..         ", 0x10, parent, 0))
        for name in sorted(node):
            c = alloc(SECTOR)
            entries.append(dirent(short(name), 0x10, c, 0))
            write_dir(node[name], prefix + (name,), c, 0 if parent is None else cluster)
        for path in sorted(p for p in files if p[:-1] == prefix):
            data = files[path]
            c = alloc(len(data))
            put(c, data)
            entries.append(dirent(short(path[-1]), 0x20, c, len(data)))
        if len(entries) > SECTOR // 32:
            raise Refused("directory too large")
        put(cluster, b"".join(entries))

    write_dir(tree, (), root, None)

    bs = bytearray(SECTOR)
    bs[0:3] = b"\xEB\x58\x90"
    bs[3:11] = b"TIROL   "
    struct.pack_into("<HBHBHHBHHHII", bs, 11, SECTOR, 1, RESERVED, NUM_FATS, 0, 0, 0xF8, 0,
                     32, 64, ESP_FIRST, lay["esp_sectors"])
    struct.pack_into("<IHHIHH", bs, 36, fat_sec, 0, 0, root, 1, 6)
    struct.pack_into("<BBBI11s8s", bs, 64, 0x80, 0, 0x29, volid, LABEL, b"FAT32   ")
    bs[510:512] = b"\x55\xAA"
    fsinfo = bytearray(SECTOR)
    struct.pack_into("<I", fsinfo, 0, 0x41615252)
    struct.pack_into("<III", fsinfo, 484, 0x61417272, nclus + 2 - nxt[0], nxt[0])
    struct.pack_into("<I", fsinfo, 508, 0xAA550000)
    for base in (0, 6):
        vol[base * SECTOR:(base + 1) * SECTOR] = bs
        vol[(base + 1) * SECTOR:(base + 2) * SECTOR] = fsinfo
    fat_bytes = struct.pack(f"<{len(fat)}I", *fat)
    for i in range(NUM_FATS):
        off = (RESERVED + i * fat_sec) * SECTOR
        vol[off:off + len(fat_bytes)] = fat_bytes
    return bytes(vol)


# ---------------------------------------------------------------- GPT writer

def gpt_header(lay, my, alt, entries_lba, disk_guid, entries_crc):
    h = bytearray(92)
    struct.pack_into("<8sIIIIQQQQ16sQIII", h, 0, b"EFI PART", 0x00010000, 92, 0, 0, my, alt,
                     lay["first_usable"], lay["last_usable"], disk_guid.bytes_le, entries_lba,
                     ENTRIES, ENTRY_SIZE, entries_crc)
    struct.pack_into("<I", h, 16, zlib.crc32(h))
    return bytes(h) + bytes(SECTOR - 92)


def build(stub: bytes, kernel: bytes, disk_mib: int = DISK_MIB) -> bytes:
    for what, b in (("stub", stub), ("kernel", kernel)):
        if len(b) > MAX_INPUT:
            raise Refused(f"{what}: larger than {MAX_INPUT} bytes")
    check_stub(stub)
    check_kernel(kernel)
    seed = hashlib.sha256(hashlib.sha256(stub).digest() + hashlib.sha256(kernel).digest()).digest()
    disk_guid, part_guid = derived_uuid(seed, "disk"), derived_uuid(seed, "esp")
    volid = int.from_bytes(hashlib.sha256(b"tirol-ec04/volid/" + seed).digest()[:4], "little")
    lay = layout(disk_mib * MIB // SECTOR)
    disk = bytearray(disk_mib * MIB)

    # Protective MBR (UEFI 2.10 §5.2.3).
    size = min(lay["last"], 0xFFFFFFFF)
    struct.pack_into("<BBBBBBBBII", disk, 446, 0, 0x00, 0x02, 0x00, 0xEE, 0xFF, 0xFF, 0xFF, 1, size)
    disk[510:512] = b"\x55\xAA"

    entry = bytearray(ENTRY_SIZE)
    struct.pack_into("<16s16sQQQ72s", entry, 0, ESP_TYPE.bytes_le, part_guid.bytes_le,
                     lay["esp_first"], lay["esp_last"], 0,
                     "EFI System".encode("utf-16-le").ljust(72, b"\0"))
    table = bytes(entry) + bytes((ENTRIES - 1) * ENTRY_SIZE)
    crc = zlib.crc32(table)
    backup_entries = lay["last"] - ENTRY_SECTORS
    disk[SECTOR:2 * SECTOR] = gpt_header(lay, 1, lay["last"], 2, disk_guid, crc)
    disk[2 * SECTOR:2 * SECTOR + len(table)] = table
    disk[backup_entries * SECTOR:backup_entries * SECTOR + len(table)] = table
    disk[lay["last"] * SECTOR:] = gpt_header(lay, lay["last"], 1, backup_entries, disk_guid, crc)

    vol = build_fat32(lay, {STUB_PATH: stub, KERNEL_PATH: kernel}, volid)
    disk[lay["esp_first"] * SECTOR:(lay["esp_last"] + 1) * SECTOR] = vol
    out = bytes(disk)
    check(out)
    return out


# ---------------------------------------------------------------- reader / check

def read_gpt_header(img: bytes, lba: int):
    h = img[lba * SECTOR:lba * SECTOR + 92]
    if len(h) < 92 or h[:8] != b"EFI PART":
        raise Refused(f"GPT: no header at LBA {lba}")
    (_, rev, hsize, hcrc, _, my, alt, fu, lu, guid, elba, n, esz,
     ecrc) = struct.unpack("<8sIIIIQQQQ16sQIII", h)
    if rev != 0x00010000 or hsize != 92:
        raise Refused(f"GPT: header at LBA {lba} revision/size unsupported")
    if zlib.crc32(h[:16] + b"\0\0\0\0" + h[20:92]) != hcrc:
        raise Refused(f"GPT: header CRC mismatch at LBA {lba}")
    if my != lba:
        raise Refused(f"GPT: header at LBA {lba} says MyLBA {my}")
    if esz != ENTRY_SIZE or not 1 <= n <= 1024:
        raise Refused("GPT: unexpected partition entry geometry")
    table = img[elba * SECTOR:elba * SECTOR + n * esz]
    if len(table) != n * esz or zlib.crc32(table) != ecrc:
        raise Refused(f"GPT: partition array CRC mismatch (header LBA {lba})")
    return {"alt": alt, "first_usable": fu, "last_usable": lu, "guid": guid,
            "entries_lba": elba, "table": table, "n": n}


def read_chain(fat, first, nclus, seen, what):
    chain, c = [], first
    while True:
        if not 2 <= c < nclus + 2:
            raise Refused(f"FAT: {what} chain leaves the volume at cluster {c}")
        if c in seen:
            raise Refused(f"FAT: {what} cross-linked or looped at cluster {c}")
        seen.add(c)
        chain.append(c)
        c = fat[c] & 0x0FFFFFFF
        if c >= 0x0FFFFFF8:
            return chain


def check(img: bytes, manifest=None):
    """Re-read `img` from its bytes; return a report or raise Refused."""
    if len(img) == 0 or len(img) % MIB:
        raise Refused("disk: size is not a whole number of MiB")
    last = len(img) // SECTOR - 1
    if img[510:512] != b"\x55\xAA" or img[446 + 4] != 0xEE:
        raise Refused("MBR: no protective MBR (type 0xEE)")
    pri = read_gpt_header(img, 1)
    if pri["alt"] != last:
        raise Refused(f"GPT: AlternateLBA {pri['alt']} is not the last LBA {last}")
    bak = read_gpt_header(img, last)
    if bak["table"] != pri["table"] or bak["guid"] != pri["guid"] or bak["alt"] != 1:
        raise Refused("GPT: backup header or array differs from primary")
    parts = []
    for i in range(pri["n"]):
        e = pri["table"][i * ENTRY_SIZE:(i + 1) * ENTRY_SIZE]
        t, _, first, lastlba = struct.unpack_from("<16s16sQQ", e)
        if t == bytes(16):
            continue
        if not pri["first_usable"] <= first <= lastlba <= pri["last_usable"]:
            raise Refused(f"GPT: partition {i} outside the usable range")
        parts.append((uuid.UUID(bytes_le=t), first, lastlba))
    for a in range(len(parts)):
        for b in range(a + 1, len(parts)):
            if parts[a][1] <= parts[b][2] and parts[b][1] <= parts[a][2]:
                raise Refused("GPT: overlapping partitions")
    esps = [p for p in parts if p[0] == ESP_TYPE]
    if len(esps) != 1:
        raise Refused(f"GPT: {len(esps)} EFI System Partitions (want exactly 1)")
    _, first, lastlba = esps[0]
    vol = memoryview(img)[first * SECTOR:(lastlba + 1) * SECTOR]

    bs = vol[:SECTOR]
    if bs[510:512] != b"\x55\xAA" or bs[0] not in (0xEB, 0xE9):
        raise Refused("ESP: no FAT boot sector")
    (bps, spc, rsvd, nfats, rootent, tot16, _media, fat16, _spt, _heads, hidden,
     tot32) = struct.unpack_from("<HBHBHHBHHHII", bs, 11)
    fat32, _, _, rootclus = struct.unpack_from("<IHHI", bs, 36)
    if bps != SECTOR or spc == 0 or nfats == 0 or rootent or tot16 or fat16 or not fat32:
        raise Refused("ESP: not a FAT32 BPB")
    if tot32 > lastlba - first + 1 or hidden != first:
        raise Refused("ESP: BPB size or hidden sectors disagree with the GPT entry")
    if bs[82:90] != b"FAT32   " or bs[66] != 0x29:
        raise Refused("ESP: FAT32 extended boot signature missing")
    data_start = rsvd + nfats * fat32
    nclus = (tot32 - data_start) // spc
    if nclus < 65525:
        raise Refused(f"ESP: {nclus} clusters is not FAT32")
    fat_raw = vol[rsvd * SECTOR:(rsvd + fat32) * SECTOR]
    for i in range(1, nfats):
        if vol[(rsvd + i * fat32) * SECTOR:(rsvd + (i + 1) * fat32) * SECTOR] != fat_raw:
            raise Refused("ESP: FAT copies differ")
    fat = struct.unpack(f"<{len(fat_raw) // 4}I", fat_raw)
    if len(fat) < nclus + 2 or fat[0] & 0x0FFFFFFF != 0x0FFFFFF8:
        raise Refused("ESP: bad FAT[0]")
    csize = spc * SECTOR
    seen = set()

    def read(first_cluster, size, what):
        chain = read_chain(fat, first_cluster, nclus, seen, what)
        data = b"".join(vol[(data_start + (c - 2) * spc) * SECTOR:
                            (data_start + (c - 2) * spc) * SECTOR + csize] for c in chain)
        if size is not None:
            if len(chain) != max(1, -(-size // csize)):
                raise Refused(f"ESP: {what} chain length disagrees with its size")
            data = data[:size]
        return data

    dirs = {}

    def lookup(dir_cluster, name, want_dir, what):
        if dir_cluster not in dirs:
            dirs[dir_cluster] = read(dir_cluster, None, what or "\\")
        raw = dirs[dir_cluster]
        found = None
        for off in range(0, len(raw), 32):
            e = raw[off:off + 32]
            if e[0] == 0:
                break
            if e[0] == 0xE5 or e[11] == 0x0F or e[11] & 0x08:
                continue
            if e[:11] == short(name):
                if found:
                    raise Refused(f"ESP: duplicate {name}")
                found = e
        if not found:
            raise Refused(f"ESP: {what}\\{name} not found")
        is_dir = bool(found[11] & 0x10)
        if is_dir != want_dir:
            raise Refused(f"ESP: {name} is {'a directory' if is_dir else 'a file'}")
        hi, = struct.unpack_from("<H", found, 20)
        lo, size = struct.unpack_from("<HI", found, 26)
        return (hi << 16) | lo, size

    def get(path):
        c, what = rootclus, ""
        for d in path[:-1]:
            c, _ = lookup(c, d, True, what)
            what += "\\" + d
        c, size = lookup(c, path[-1], False, what)
        return read(c, size, "\\".join(path))

    stub, kernel = get(STUB_PATH), get(KERNEL_PATH)
    report = {
        "v": 0,
        "disk_bytes": len(img),
        "sha256": hashlib.sha256(img).hexdigest(),
        "disk_guid": str(uuid.UUID(bytes_le=pri["guid"])),
        "esp": {"first_lba": first, "last_lba": lastlba, "clusters": nclus},
        "stub": {"path": "\\" + "\\".join(STUB_PATH), "bytes": len(stub),
                 "sha256": hashlib.sha256(stub).hexdigest(), **check_stub(stub)},
        "kernel": {"path": "\\" + "\\".join(KERNEL_PATH), "bytes": len(kernel),
                   "sha256": hashlib.sha256(kernel).hexdigest(), **check_kernel(kernel)},
    }
    if manifest is not None:
        for k in ("sha256", "disk_bytes"):
            if manifest.get(k) != report[k]:
                raise Refused(f"manifest: {k} differs from the image")
        for k in ("stub", "kernel"):
            if manifest.get(k, {}).get("sha256") != report[k]["sha256"]:
                raise Refused(f"manifest: {k} sha256 differs from the image")
    return report


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    b.add_argument("--stub", type=Path, required=True)
    b.add_argument("--kernel", type=Path, required=True)
    b.add_argument("--out", type=Path, required=True)
    b.add_argument("--manifest", type=Path)
    b.add_argument("--disk-mib", type=int, default=DISK_MIB)
    c = sub.add_parser("check")
    c.add_argument("image", type=Path)
    c.add_argument("--manifest", type=Path)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "build":
            img = build(a.stub.read_bytes(), a.kernel.read_bytes(), a.disk_mib)
            tmp = a.out.with_name(a.out.name + ".tmp")
            tmp.write_bytes(img)
            tmp.replace(a.out)
            report = check(img)
            if a.manifest:
                a.manifest.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        else:
            manifest = json.loads(a.manifest.read_text()) if a.manifest else None
            report = check(a.image.read_bytes(), manifest)
    except Refused as e:
        print(f"REFUSED: {e}", file=sys.stderr)
        return 2
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
