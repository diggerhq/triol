#!/usr/bin/env python3
"""Second, independent reading of an embedded signature (stdlib only, no shared code with
the Rust crate): prints one JSON line per file with the cdhash of the strongest
CodeDirectory, its hash type, code-slot count and whether every code page matches."""
import hashlib, json, struct, sys

RANK = {1: 1, 3: 2, 2: 3, 4: 4}
ALG = {1: "sha1", 2: "sha256", 3: "sha256", 4: "sha384"}

def read(path):
    b = open(path, "rb").read()
    magic, cpu, _, _, ncmds, _ = struct.unpack_from("<IIIIII", b, 0)
    assert magic == 0xFEEDFACF and cpu == 0x0100000C
    off, sig = 32, None
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, off)
        if cmd == 0x1D:
            sig = struct.unpack_from("<II", b, off + 8)
        off += size
    so, _ = sig
    _, _, count = struct.unpack_from(">III", b, so)
    best = None
    for i in range(count):
        slot, boff = struct.unpack_from(">II", b, so + 12 + 8 * i)
        if slot == 0 or 0x1000 <= slot < 0x1005:
            at = so + boff
            m, ln = struct.unpack_from(">II", b, at)
            assert m == 0xFADE0C02
            cd = b[at:at + ln]
            hoff, = struct.unpack_from(">I", cd, 16)
            ncode, limit = struct.unpack_from(">II", cd, 28)
            hsize, htype, _, pshift = cd[36], cd[37], cd[38], cd[39]
            if best is None or RANK[htype] > RANK[best[1]]:
                best = (cd, htype, hoff, ncode, limit, hsize, pshift)
    cd, htype, hoff, ncode, limit, hsize, pshift = best
    ps = 1 << pshift if pshift else limit
    ok = all(
        hashlib.new(ALG[htype], b[i * ps:min((i + 1) * ps, limit)]).digest()[:hsize]
        == cd[hoff + i * hsize:hoff + (i + 1) * hsize]
        for i in range(ncode))
    return {"file": path.rsplit("/", 1)[-1], "cdhash": hashlib.new(ALG[htype], cd).hexdigest()[:40],
            "hash_type": htype, "code_slots": ncode, "pages_ok": ok}

for p in sys.argv[1:]:
    print(json.dumps(read(p)))
