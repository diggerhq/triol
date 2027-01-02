#!/usr/bin/env python3
"""Grade N08 wire v0 vectors. An independent Python model of the format (written from
README "Wire v0", not from the C code) encodes each vector's typed value; the result
must equal the vector's recorded hex and the C encoder's output. Reject vectors are fed
to the C decoder, which must refuse them. Original work, Apache-2.0.

usage: grade_vectors.py vectors.json c_output.txt [test_ipc child]
"""
import json
import struct
import subprocess
import sys

TAGS = {"nil": 0, "bool": 1, "int": 2, "double": 3, "string": 4, "data": 5,
        "number_int": 6, "number_double": 7, "date": 8, "null": 9,
        "array": 10, "dict": 11, "object": 12}


def u32(n):
    return struct.pack("<I", n)


def enc(v, depth=0):
    if depth > 32:
        raise ValueError("too deep")
    kind, val = v[0], v[1] if len(v) > 1 else None
    out = bytes([TAGS[kind]])
    if kind in ("nil", "null"):
        return out
    if kind == "bool":
        return out + bytes([1 if val else 0])
    if kind in ("int", "number_int"):
        return out + struct.pack("<q", val)
    if kind in ("double", "number_double", "date"):
        return out + struct.pack("<d", val)
    if kind == "string":
        b = val.encode("utf-8")
        return out + u32(len(b)) + b
    if kind == "data":
        b = bytes.fromhex(val)
        return out + u32(len(b)) + b
    if kind == "array":
        return out + u32(len(val)) + b"".join(enc(x, depth + 1) for x in val)
    if kind == "dict":
        return out + u32(len(val)) + b"".join(enc(k, depth + 1) + enc(x, depth + 1) for k, x in val)
    if kind == "object":
        cls, fields = val
        c = cls.encode()
        body = b"".join(u32(len(k.encode())) + k.encode() + enc(x, depth + 1) for k, x in fields)
        return out + u32(len(c)) + c + u32(len(fields)) + body
    raise ValueError(kind)


def main():
    vec = json.load(open(sys.argv[1]))
    c_out = {}
    for line in open(sys.argv[2]):
        parts = line.split()
        if len(parts) == 3 and parts[0] == "vector":
            c_out[parts[1]] = parts[2]
    bad = 0
    for v in vec["encode"]:
        model = enc(v["value"]).hex()
        c = c_out.get(v["name"])
        ok = model == v["hex"] == c
        bad += not ok
        print(f"{'ok  ' if ok else 'FAIL'} encode {v['name']}" +
              ("" if ok else f"\n  recorded {v['hex']}\n  model    {model}\n  C        {c}"))
    if len(sys.argv) > 4:
        tool, child = sys.argv[3], sys.argv[4]
        for v in vec["reject"]:
            r = subprocess.run([tool, child, "decode", v["hex"]], capture_output=True, text=True)
            ok = r.stdout.strip() == "reject"
            bad += not ok
            print(f"{'ok  ' if ok else 'FAIL'} reject {v['name']} ({r.stdout.strip() or r.returncode})")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
