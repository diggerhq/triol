#!/usr/bin/env python3
"""AZ08: reproducible Azure fixed VHD with a GPT disk and a FAT32 EFI system partition.

    vhd.py build --out disk.vhd [--size 64M] --file EFI/BOOT/BOOTAA64.EFI=stub.efi \
                 --file TIROL/KERNEL.ELF=kernel.elf
    vhd.py verify disk.vhd

`build` writes a byte-for-byte reproducible image: every identifier (disk GUID, partition
GUID, FAT volume id, VHD unique id) is derived from a SHA-256 over the size and the
(path, content) list; every timestamp is fixed (FAT 1980-01-01 00:00, VHD footer 0). Input
file mtimes, names on the host, the clock, TZ and umask do not reach the output.

`verify` is the gate run before any upload. It refuses, with a named error, anything Azure
would not take as an OS disk: no `conectix` footer, a bad footer checksum, a dynamic or
differencing VHD, a virtual size that is not a whole number of MiB, a file length that does
not match the footer, a broken GPT (either copy) or a missing EFI system partition.

Written from the Microsoft VHD Image Format Specification (footer, CHS geometry, checksum),
the UEFI Specification (GPT, protective MBR, ESP type GUID) and the Microsoft FAT32 File
System Specification (BPB, FSInfo, directory entries). Original code.
"""
import argparse
import hashlib
import struct
import sys
import uuid
import zlib

SECTOR = 512
MIB = 1 << 20
ESP_TYPE = uuid.UUID("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
GPT_ENTRIES = 128
GPT_ENTRY_SIZE = 128
GPT_ARRAY_SECTORS = GPT_ENTRIES * GPT_ENTRY_SIZE // SECTOR  # 32
ESP_FIRST_LBA = 2048  # 1 MiB aligned
FAT32_MIN_CLUSTERS = 65525
FAT_DATE_1980_01_01 = (0 << 9) | (1 << 5) | 1
VHD_TYPE_FIXED, VHD_TYPE_DYNAMIC, VHD_TYPE_DIFF = 2, 3, 4
AZURE_MAX_OS_DISK = 4095 * (1 << 30)  # 4 TiB less 1 GiB, a safe upper bound


class VhdError(Exception):
    """Named refusal: `code` is a stable token for tests and logs."""

    def __init__(self, code, msg):
        super().__init__(f"{code}: {msg}")
        self.code = code


# ---------------------------------------------------------------- helpers


def parse_size(s):
    mult = {"K": 1 << 10, "M": MIB, "G": 1 << 30}
    s = s.strip().upper().removesuffix("B").removesuffix("I")
    if s and s[-1] in mult:
        return int(s[:-1]) * mult[s[-1]]
    return int(s)


def derived_guid(digest, label):
    b = bytearray(hashlib.sha256(digest + label.encode()).digest()[:16])
    b[6] = (b[6] & 0x0F) | 0x40  # version 4 layout, deterministic content
    b[8] = (b[8] & 0x3F) | 0x80
    return uuid.UUID(bytes=bytes(b))


def short_name(part):
    """8.3 name, upper case, as the 11-byte directory field. Refuses anything needing LFN."""
    if part in (".", "..") or not part:
        raise VhdError("bad-path", f"path component {part!r}")
    base, _, ext = part.partition(".")
    ok = set("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-~!#$%&'(){}^@`")
    if (part != part.upper() or "." in ext or not 1 <= len(base) <= 8 or len(ext) > 3
            or not set(base + ext) <= ok):
        raise VhdError("bad-path", f"{part!r} is not an upper-case 8.3 name")
    return base.ljust(8).encode() + ext.ljust(3).encode()


# ---------------------------------------------------------------- FAT32


def fat32_layout(total):
    reserved, nfats = 32, 2
    fatsz = 1
    while True:
        clusters = total - reserved - nfats * fatsz
        need = -(-(clusters + 2) * 4 // SECTOR)
        if need <= fatsz:
            break
        fatsz = need
    if clusters < FAT32_MIN_CLUSTERS:
        raise VhdError("esp-too-small", f"{clusters} clusters < {FAT32_MIN_CLUSTERS}; raise --size")
    return reserved, nfats, fatsz, clusters


def dirent(name11, attr, cluster, size):
    return struct.pack("<11sBBBHHHHHHHI", name11, attr, 0, 0, 0, FAT_DATE_1980_01_01,
                       FAT_DATE_1980_01_01, cluster >> 16, 0, FAT_DATE_1980_01_01,
                       cluster & 0xFFFF, size)


def build_fat32(total, hidden, files, volid):
    """files: sorted list of (path tuple of 11-byte names, bytes). Returns partition bytes."""
    reserved, nfats, fatsz, nclusters = fat32_layout(total)
    # Tree: dict name11 -> subtree dict or bytes.
    root = {}
    for parts, data in files:
        node = root
        for p in parts[:-1]:
            node = node.setdefault(p, {})
            if not isinstance(node, dict):
                raise VhdError("bad-path", f"{p!r} is both a file and a directory")
        if parts[-1] in node:
            raise VhdError("bad-path", f"duplicate {parts!r}")
        node[parts[-1]] = data

    fat = [0x0FFFFFF8, 0x0FFFFFFF]
    clusters = {}  # cluster number -> bytes (one sector each)
    nxt = [2]

    def alloc(nbytes):
        n = max(1, -(-nbytes // SECTOR))
        first = nxt[0]
        if first + n - 2 > nclusters:
            raise VhdError("esp-full", "files do not fit the ESP")
        for i in range(n):
            fat.append(first + i + 1 if i < n - 1 else 0x0FFFFFFF)
        nxt[0] += n
        return first, n

    def write(first, data):
        for i in range(0, max(len(data), 1), SECTOR):
            clusters[first + i // SECTOR] = data[i:i + SECTOR]

    def place_dir(node, self_cl, parent_cl):
        entries = []
        if self_cl != 2:
            entries.append(dirent(b".          ", 0x10, self_cl, 0))
            entries.append(dirent(b"..         ", 0x10, 0 if parent_cl == 2 else parent_cl, 0))
        else:
            entries.append(dirent(b"TIROL ESP  ", 0x08, 0, 0))
        kids = []
        for name in sorted(node):
            child = node[name]
            if isinstance(child, dict):
                n_entries = len(child) + 2
                first, _ = alloc(n_entries * 32)
                entries.append(dirent(name, 0x10, first, 0))
                kids.append((child, first))
            else:
                first = 0
                if child:
                    first, _ = alloc(len(child))
                    write(first, child)
                entries.append(dirent(name, 0x20, first, len(child)))
        write(self_cl, b"".join(entries))
        for child, first in kids:
            place_dir(child, first, self_cl)

    root_first, _ = alloc((len(root) + 1) * 32)
    assert root_first == 2
    place_dir(root, 2, 2)
    used = nxt[0] - 2

    bs = bytearray(SECTOR)
    bs[0:3] = b"\xEB\x58\x90"
    bs[3:11] = b"TIROLAZ8"
    struct.pack_into("<HBHBHHBHHHII", bs, 11, SECTOR, 1, reserved, nfats, 0, 0, 0xF8, 0, 63, 255,
                     hidden, total)
    struct.pack_into("<IHHIHH", bs, 36, fatsz, 0, 0, 2, 1, 6)
    struct.pack_into("<BBBI11s8s", bs, 64, 0x80, 0, 0x29, volid, b"TIROL ESP  ", b"FAT32   ")
    bs[510:512] = b"\x55\xAA"
    fsinfo = bytearray(SECTOR)
    struct.pack_into("<I", fsinfo, 0, 0x41615252)
    struct.pack_into("<III", fsinfo, 484, 0x61417272, nclusters - used, nxt[0])
    struct.pack_into("<I", fsinfo, 508, 0xAA550000)

    out = bytearray(total * SECTOR)
    for base in (0, 6):
        out[(base) * SECTOR:(base + 1) * SECTOR] = bs
        out[(base + 1) * SECTOR:(base + 2) * SECTOR] = fsinfo
    fat_bytes = struct.pack(f"<{len(fat)}I", *fat)
    for i in range(nfats):
        off = (reserved + i * fatsz) * SECTOR
        out[off:off + len(fat_bytes)] = fat_bytes
    data0 = reserved + nfats * fatsz
    for cl, data in clusters.items():
        off = (data0 + cl - 2) * SECTOR
        out[off:off + len(data)] = data
    return bytes(out)


# ---------------------------------------------------------------- GPT


def gpt_header(disk_guid, current, backup, first_usable, last_usable, entries_lba, entries_crc):
    h = bytearray(92)
    struct.pack_into("<8sIIIIQQQQ16sQIII", h, 0, b"EFI PART", 0x00010000, 92, 0, 0, current,
                     backup, first_usable, last_usable, disk_guid.bytes_le, entries_lba,
                     GPT_ENTRIES, GPT_ENTRY_SIZE, entries_crc)
    struct.pack_into("<I", h, 16, zlib.crc32(h))
    return bytes(h).ljust(SECTOR, b"\0")


def esp_range(nsect):
    last_usable = nsect - 1 - GPT_ARRAY_SECTORS - 1
    end = (last_usable + 1) // 2048 * 2048  # end on a 1 MiB boundary
    return ESP_FIRST_LBA, end - 1, last_usable


# ---------------------------------------------------------------- VHD footer


def chs(size):
    ts = min(size // SECTOR, 65535 * 16 * 255)
    if ts >= 65535 * 16 * 63:
        spt, heads = 255, 16
        cth = ts // spt
    else:
        spt = 17
        cth = ts // spt
        heads = max((cth + 1023) // 1024, 4)
        if cth >= heads * 1024 or heads > 16:
            spt, heads = 31, 16
            cth = ts // spt
        if cth >= heads * 1024:
            spt, heads = 63, 16
            cth = ts // spt
    return cth // heads, heads, spt


def vhd_checksum(footer):
    f = bytearray(footer)
    f[64:68] = b"\0\0\0\0"
    return ~sum(f) & 0xFFFFFFFF


def vhd_footer(size, unique):
    f = bytearray(SECTOR)
    cyl, heads, spt = chs(size)
    struct.pack_into(">8sIIQI4sI4sQQHBBI", f, 0, b"conectix", 2, 0x00010000,
                     0xFFFFFFFFFFFFFFFF, 0, b"tirl", 0x00010000, b"Wi2k", size, size,
                     cyl, heads, spt, VHD_TYPE_FIXED)
    f[68:84] = unique.bytes
    struct.pack_into(">I", f, 64, vhd_checksum(f))
    return bytes(f)


# ---------------------------------------------------------------- build / verify


def build(size, files):
    if size % MIB:
        raise VhdError("size-not-mib-aligned", f"{size} is not a multiple of 1 MiB")
    if size > AZURE_MAX_OS_DISK:
        raise VhdError("size-too-large", f"{size} exceeds the Azure OS disk limit")
    norm = []
    for path, data in files:
        parts = tuple(short_name(p) for p in path.strip("/").split("/"))
        norm.append((path.strip("/"), parts, data))
    norm.sort(key=lambda t: t[1])
    h = hashlib.sha256(b"tirol-az08-v0\0" + struct.pack("<Q", size))
    for path, _, data in norm:
        h.update(path.encode() + b"\0" + struct.pack("<Q", len(data)) + hashlib.sha256(data).digest())
    digest = h.digest()
    disk_guid = derived_guid(digest, "disk")
    part_guid = derived_guid(digest, "esp")
    unique = derived_guid(digest, "vhd")
    volid = struct.unpack("<I", hashlib.sha256(digest + b"fatvol").digest()[:4])[0]

    nsect = size // SECTOR
    first, last, last_usable = esp_range(nsect)
    esp = build_fat32(last - first + 1, first, [(p, d) for _, p, d in norm], volid)

    entry = bytearray(GPT_ENTRY_SIZE)
    struct.pack_into("<16s16sQQQ72s", entry, 0, ESP_TYPE.bytes_le, part_guid.bytes_le, first, last,
                     0, "EFI system partition".encode("utf-16-le"))
    entries = bytes(entry).ljust(GPT_ARRAY_SECTORS * SECTOR, b"\0")
    ecrc = zlib.crc32(entries)

    mbr = bytearray(SECTOR)
    struct.pack_into("<B3sB3sII", mbr, 446, 0, b"\x00\x02\x00", 0xEE, b"\xFF\xFF\xFF", 1,
                     min(nsect - 1, 0xFFFFFFFF))
    mbr[510:512] = b"\x55\xAA"

    disk = bytearray(size)
    disk[0:SECTOR] = mbr
    disk[SECTOR:2 * SECTOR] = gpt_header(disk_guid, 1, nsect - 1, 34, last_usable, 2, ecrc)
    disk[2 * SECTOR:34 * SECTOR] = entries
    disk[first * SECTOR:(last + 1) * SECTOR] = esp
    b_entries = nsect - 1 - GPT_ARRAY_SECTORS
    disk[b_entries * SECTOR:(nsect - 1) * SECTOR] = entries
    disk[(nsect - 1) * SECTOR:] = gpt_header(disk_guid, nsect - 1, 1, 34, last_usable, b_entries, ecrc)
    return bytes(disk) + vhd_footer(size, unique)


def verify(blob):
    """Returns a dict of facts; raises VhdError with a stable code on refusal."""
    if len(blob) < 2 * SECTOR:
        raise VhdError("too-short", f"{len(blob)} bytes")
    f = blob[-SECTOR:]
    if f[0:8] != b"conectix":
        if blob[0:8] == b"conectix":
            raise VhdError("dynamic-vhd", "footer copy at offset 0 only (dynamic/differencing layout)")
        raise VhdError("no-footer", "no conectix cookie in the last 512 bytes")
    (cookie, features, version, data_off, ts, app, appver, host, orig, cur, cyl, heads, spt,
     dtype, csum) = struct.unpack_from(">8sIIQI4sI4sQQHBBII", f, 0)
    if csum != vhd_checksum(f):
        raise VhdError("bad-footer-checksum", f"{csum:#x} != {vhd_checksum(f):#x}")
    if dtype == VHD_TYPE_DYNAMIC:
        raise VhdError("dynamic-vhd", "disk type 3 (dynamic); Azure needs a fixed VHD")
    if dtype == VHD_TYPE_DIFF:
        raise VhdError("differencing-vhd", "disk type 4 (differencing)")
    if dtype != VHD_TYPE_FIXED:
        raise VhdError("bad-disk-type", f"disk type {dtype}")
    if version != 0x00010000 or data_off != 0xFFFFFFFFFFFFFFFF:
        raise VhdError("bad-footer", f"version {version:#x} data offset {data_off:#x}")
    if cur % MIB:
        raise VhdError("size-not-mib-aligned", f"virtual size {cur} is not a multiple of 1 MiB")
    if len(blob) != cur + SECTOR:
        raise VhdError("length-mismatch", f"file {len(blob)} != virtual size {cur} + 512")
    if cur > AZURE_MAX_OS_DISK:
        raise VhdError("size-too-large", f"{cur}")
    disk = memoryview(blob)[:cur]
    nsect = cur // SECTOR
    if bytes(disk[510:512]) != b"\x55\xAA" or disk[446 + 4] != 0xEE:
        raise VhdError("no-protective-mbr", "LBA 0 is not a GPT protective MBR")

    def header(lba, other):
        h = bytes(disk[lba * SECTOR:lba * SECTOR + 92])
        if h[0:8] != b"EFI PART":
            raise VhdError("bad-gpt", f"no header signature at LBA {lba}")
        z = bytearray(h)
        z[16:20] = b"\0\0\0\0"
        if struct.unpack_from("<I", h, 16)[0] != zlib.crc32(z):
            raise VhdError("bad-gpt", f"header CRC at LBA {lba}")
        (_, _, _, _, _, cur_lba, alt, fu, lu, guid, elba, n, esz, ecrc) = struct.unpack_from(
            "<8sIIIIQQQQ16sQIII", h, 0)
        if cur_lba != lba or alt != other or esz != GPT_ENTRY_SIZE:
            raise VhdError("bad-gpt", f"header fields at LBA {lba}")
        arr = bytes(disk[elba * SECTOR:elba * SECTOR + n * esz])
        if zlib.crc32(arr) != ecrc:
            raise VhdError("bad-gpt", f"entry array CRC (header at LBA {lba})")
        return guid, arr, fu, lu

    g1, a1, fu, lu = header(1, nsect - 1)
    g2, a2, _, _ = header(nsect - 1, 1)
    if (g1, a1) != (g2, a2):
        raise VhdError("bad-gpt", "primary and backup GPT differ")
    esp = None
    for i in range(0, len(a1), GPT_ENTRY_SIZE):
        t, _, first, last = struct.unpack_from("<16s16sQQ", a1, i)
        if t == ESP_TYPE.bytes_le:
            esp = (first, last)
    if not esp or not fu <= esp[0] <= esp[1] <= lu:
        raise VhdError("no-esp", "no EFI system partition inside the usable range")
    bs = bytes(disk[esp[0] * SECTOR:(esp[0] + 1) * SECTOR])
    if bs[510:512] != b"\x55\xAA" or bs[82:90] != b"FAT32   ":
        raise VhdError("bad-esp", "ESP does not start with a FAT32 boot sector")
    return {
        "virtual_size": cur,
        "disk_type": "fixed",
        "chs": [cyl, heads, spt],
        "creator": app.decode("latin1"),
        "disk_guid": str(uuid.UUID(bytes_le=g1)),
        "esp_lba": list(esp),
    }


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    b.add_argument("--out", required=True)
    b.add_argument("--size", default="64M")
    b.add_argument("--file", action="append", default=[], metavar="ESP/PATH=HOSTFILE")
    v = sub.add_parser("verify")
    v.add_argument("vhd")
    a = ap.parse_args(argv)
    try:
        if a.cmd == "build":
            files = []
            for spec in a.file:
                dest, sep, src = spec.partition("=")
                if not sep:
                    raise VhdError("bad-path", f"--file {spec!r} needs DEST=SRC")
                with open(src, "rb") as fh:
                    files.append((dest, fh.read()))
            img = build(parse_size(a.size), files)
            verify(img)
            with open(a.out, "wb") as fh:
                fh.write(img)
            print(f"{hashlib.sha256(img).hexdigest()}  {a.out}")
        else:
            with open(a.vhd, "rb") as fh:
                facts = verify(fh.read())
            print("VHD OK " + " ".join(f"{k}={v}" for k, v in facts.items()))
    except VhdError as e:
        print(f"VHD REFUSED {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
