#!/usr/bin/env python3
"""Host side of F09 job I/O: an independent implementation of the TWV1 volume and TREC
record formats (see src/volume.rs and src/job.rs).

  twv.py stage <kind> <dir> <out.img>      base|input volume from a flat directory
  twv.py scratch <out.img> <sectors> [nonce-hex]
  twv.py extract <scratch.img> <nonce-hex> <out-dir>
  twv.py hash <img>

Stage is reproducible: files are taken in byte order of their names, the header holds no
time, owner, path or random field, and the id is derived from the payload digest.
"""
import hashlib
import json
import os
import secrets
import struct
import sys

SECTOR = 512
MAGIC = b"TIROLVOL"
KINDS = {"base": 1, "input": 2, "scratch": 3}
ENTRY = 64
NAME_OK = set(b"abcdefghijklmnopqrstuvwxyz0123456789._-")
K_FILE, K_LOG, K_END, K_FULL = 1, 2, 3, 4
REC_HDR = 96


class Bad(Exception):
    pass


def pad(b):
    return b + b"\0" * (-len(b) % SECTOR)


def header(kind, ident, sectors, entries, payload_digest):
    h = bytearray(SECTOR)
    h[0:8] = MAGIC
    struct.pack_into("<II", h, 8, 1, kind)
    h[16:32] = ident
    struct.pack_into("<QI", h, 32, sectors, entries)
    h[48:80] = payload_digest
    h[480:512] = hashlib.sha256(bytes(h[:480])).digest()
    return bytes(h)


def name_ok(n):
    return 1 <= len(n) <= 39 and set(n) <= NAME_OK and n not in (b".", b"..")


def build(kind, files):
    """files: dict name(bytes) -> data(bytes). Returns the image bytes."""
    names = sorted(files)
    for n in names:
        if not name_ok(n):
            raise Bad(f"bad name {n!r}")
    table_len = -(-len(names) * ENTRY // SECTOR) * SECTOR
    off = SECTOR + table_len
    table, data = bytearray(), bytearray()
    for n in names:
        d = files[n]
        table += n.ljust(40, b"\0") + struct.pack("<QQ", off, len(d)) + bytes(8)
        data += pad(d)
        off += len(pad(d))
    payload = pad(bytes(table)) + bytes(data)
    if len(payload) == 0:
        raise Bad("empty volume")
    dig = hashlib.sha256(payload).digest()
    sectors = 1 + len(payload) // SECTOR
    return header(KINDS[kind], dig[:16], sectors, len(names), dig) + payload


def stage(kind, src):
    files = {}
    for name in sorted(os.listdir(src)):
        p = os.path.join(src, name)
        if os.path.islink(p) or not os.path.isfile(p):
            raise Bad(f"only regular files may be staged: {name}")
        with open(p, "rb") as f:
            files[name.encode()] = f.read()
    return build(kind, files)


def scratch(sectors, nonce):
    if sectors < 2 or len(nonce) != 16:
        raise Bad("scratch needs >= 2 sectors and a 16-byte nonce")
    return header(3, nonce, sectors, 0, bytes(32)) + bytes((sectors - 1) * SECTOR)


def parse_header(img):
    h = img[:SECTOR]
    if len(h) < SECTOR or h[:8] != MAGIC:
        raise Bad("magic")
    if hashlib.sha256(h[:480]).digest() != h[480:512]:
        raise Bad("header digest")
    ver, kind = struct.unpack_from("<II", h, 8)
    sectors, entries = struct.unpack_from("<QI", h, 32)
    if ver != 1:
        raise Bad("version")
    if sectors * SECTOR > len(img):
        raise Bad("truncated")
    return kind, bytes(h[16:32]), sectors, entries, bytes(h[48:80])


def read_volume(img):
    """Check a base/input image completely; return {name: data}."""
    kind, ident, sectors, entries, dig = parse_header(img)
    if kind not in (1, 2):
        raise Bad("kind")
    payload = img[SECTOR:sectors * SECTOR]
    if hashlib.sha256(payload).digest() != dig or dig[:16] != ident:
        raise Bad("payload digest")
    files = {}
    for i in range(entries):
        r = payload[i * ENTRY:(i + 1) * ENTRY]
        name = r[:40].rstrip(b"\0")
        off, ln = struct.unpack_from("<QQ", r, 40)
        files[name] = img[off:off + ln]
    return files


def extract(img, nonce):
    """Parse a scratch image written by the guest. Returns a dict:
    {"state": "end"|"full", "status": int, "files": {name: bytes}, "logs": [bytes], "records": n}
    Raises Bad for anything else: wrong nonce (stale), torn, corrupt or missing terminator."""
    kind, ident, sectors, _, _ = parse_header(img)
    if kind != 3:
        raise Bad("not scratch")
    if ident != nonce:
        raise Bad("stale: scratch belongs to another run")
    pos, seq = 1, 0
    files, logs = {}, []
    while True:
        if pos >= sectors:
            raise Bad("no terminator")
        base = pos * SECTOR
        h = img[base:base + REC_HDR]
        if h[:4] != b"TREC":
            raise Bad(f"no terminator (sector {pos})" if h[:4] == bytes(4) else f"bad record at sector {pos}")
        rseq, rkind, nlen, dlen = struct.unpack_from("<IIIQ", h, 4)
        rnonce, rdig = h[24:40], h[40:72]
        if rnonce != nonce:
            raise Bad(f"stale record at sector {pos}")
        if rseq != seq:
            raise Bad(f"sequence {rseq} != {seq}")
        if any(h[72:96]):
            raise Bad("header padding")
        total = REC_HDR + nlen + dlen
        need = -(-total // SECTOR)
        if pos + need > sectors:
            raise Bad("record past end")
        body = img[base + REC_HDR:base + total]
        name, data = body[:nlen], body[nlen:]
        d = hashlib.sha256(nonce + struct.pack("<II", rseq, rkind) + name + data).digest()
        if d != rdig:
            raise Bad(f"digest of record {rseq}")
        if any(img[base + total:base + need * SECTOR]):
            raise Bad("record padding")
        pos += need
        if rkind in (K_END, K_FULL):
            status, count = struct.unpack("<iI", data) if rkind == K_END else struct.unpack("<II", data)
            if count != seq or nlen != 0:
                raise Bad("terminator count")
            if any(img[pos * SECTOR:sectors * SECTOR]):
                raise Bad("bytes after terminator")
            return {"state": "end" if rkind == K_END else "full", "status": status,
                    "files": files, "logs": logs, "records": seq}
        if rkind == K_FILE:
            if name in files or not name_ok(name):
                raise Bad("file name")
            files[name] = data
        elif rkind == K_LOG:
            logs.append(data)
        else:
            raise Bad("record kind")
        seq += 1


def main(argv):
    cmd = argv[1] if len(argv) > 1 else ""
    if cmd == "stage" and len(argv) == 5:
        img = stage(argv[2], argv[3])
        with open(argv[4], "wb") as f:
            f.write(img)
        print(hashlib.sha256(img).hexdigest())
    elif cmd == "scratch" and len(argv) in (4, 5):
        nonce = bytes.fromhex(argv[4]) if len(argv) == 5 else secrets.token_bytes(16)
        with open(argv[2], "wb") as f:
            f.write(scratch(int(argv[3]), nonce))
        print(nonce.hex())
    elif cmd == "extract" and len(argv) == 5:
        with open(argv[2], "rb") as f:
            r = extract(f.read(), bytes.fromhex(argv[3]))
        os.makedirs(argv[4], exist_ok=False)
        for n, d in r["files"].items():
            with open(os.path.join(argv[4], n.decode()), "wb") as f:
                f.write(d)
        print(json.dumps({"state": r["state"], "status": r["status"], "records": r["records"],
                          "logs": [l.decode("latin-1") for l in r["logs"]]}))
    elif cmd == "hash" and len(argv) == 3:
        with open(argv[2], "rb") as f:
            print(hashlib.sha256(f.read()).hexdigest())
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except Bad as e:
        print(f"twv: {e}", file=sys.stderr)
        sys.exit(1)
