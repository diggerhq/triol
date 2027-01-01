#!/usr/bin/env python3
"""U20 independent checks, written apart from the Rust code.

  check.py grade FILE   grade a T0 v0 transcript of the notification flow
  check.py wire FILE    re-encode vectors/wire.txt from this file's own model

grade passes only if: records are well-formed T0 lines; no PANIC or
UNSUPPORTED; the shell (launch 1) showed a banner for the app with actions;
the app answered with a response whose action is one of that banner's
actions; the app exited 0; END is last.
"""
import re
import struct
import sys

REC = re.compile(r"^T0 (START \d+|EXIT \d+ -?\d+|DATA \d+ \d+ [0-9a-f]*|"
                 r"UNSUPPORTED \d+ [0-9a-z_]{1,32}|PANIC .{0,120}|END)$")


def fail(msg):
    print(f"FAIL {msg}")
    sys.exit(1)


def grade(path):
    lines = open(path, encoding="ascii").read().splitlines()
    if not lines or lines[-1] != "T0 END":
        fail("missing END")
    banners, responses, started, exits = {}, [], set(), {}
    for ln in lines:
        if not REC.match(ln):
            fail(f"malformed record: {ln!r}")
        f = ln.split(" ")
        if f[1] == "UNSUPPORTED":
            fail(f"unsupported launch={f[2]} symbol={f[3]}")
        if f[1] == "PANIC":
            fail(f"panic: {ln[9:]}")
        if f[1] == "START":
            started.add(int(f[2]))
        if f[1] == "EXIT":
            exits[int(f[2])] = int(f[3])
        if f[1] == "DATA":
            text = bytes.fromhex(f[4]).decode("ascii")
            kv = dict(p.split("=", 1) for p in text.split()[1:])
            if f[2] == "1" and text.startswith("banner "):
                banners[int(kv["launch"])] = kv["actions"].split(",")
            elif text.startswith("response "):
                responses.append((int(f[2]), kv["action"]))
    if not responses:
        fail("no response delivered")
    for launch, act in responses:
        if launch not in started:
            fail(f"response from launch {launch} that never started")
        if act not in banners.get(launch, []):
            fail(f"action {act!r} not offered by a banner of launch {launch}")
        if exits.get(launch) != 0:
            fail(f"launch {launch} did not exit 0")
    print(f"PASS {path}: {len(responses)} response(s)")


def s(x):
    b = x.encode()
    return struct.pack("<H", len(b)) + b


def hdr(kind, launch, key):
    return bytes([0, kind]) + struct.pack("<IQ", launch, key)


VECTORS = {
    "show": hdr(1, 2, 1) + s("Hydrate") + s("") + s("Time for water") + bytes([1, 2])
    + s("drink") + s("Drink") + struct.pack("<I", 4)
    + s("snooze") + s("Later") + struct.pack("<I", 0),
    "withdraw": hdr(2, 2, 1),
    "activate": hdr(3, 2, 1) + s("drink"),
    "dismiss": hdr(4, 2, 1),
}


def wire(path):
    got = {}
    for ln in open(path, encoding="ascii"):
        if ln.strip() and not ln.startswith("#"):
            name, hexs = ln.split()
            got[name] = hexs
    want = {k: v.hex() for k, v in VECTORS.items()}
    if got != want:
        fail(f"wire vectors differ from the Python model: {got} != {want}")
    print(f"PASS {path}: {len(got)} vectors")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("grade", "wire"):
        print(__doc__)
        sys.exit(2)
    {"grade": grade, "wire": wire}[sys.argv[1]](sys.argv[2])
