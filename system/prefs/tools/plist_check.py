#!/usr/bin/env python3
"""Independent check of Y02's bplist00 output with Python's plistlib (a separate
implementation of the format): every pinned encoding must decode to the pinned value,
and plistlib's own binary writer (sort_keys=True) must produce the same bytes.

Run: python3 -I system/prefs/tools/plist_check.py system/prefs/vectors/*.json
Exit 1 on any mismatch.
"""
import datetime, json, plistlib, sys

EPOCH = datetime.datetime(2001, 1, 1)


def to_py(v):
    (k, x), = v.items()
    if k == "bool" or k == "int" or k == "string":
        return x
    if k == "real":
        return float(x)
    if k == "date":
        return EPOCH + datetime.timedelta(seconds=x)
    if k == "data":
        return bytes.fromhex(x)
    if k == "array":
        return [to_py(e) for e in x]
    if k == "dict":
        return {a: to_py(b) for a, b in x.items()}
    raise ValueError(k)


def same(a, b):
    # plistlib reads 0x2n reals as float and ints as int; bool is a subclass of int.
    if type(a) is not type(b):
        return False
    if isinstance(a, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    return a == b


def main(paths):
    bad = 0
    n = 0
    for p in paths:
        d = json.load(open(p))
        assert d["v"] == 0, p
        for e in d.get("bplist", []) + d.get("files", []):
            n += 1
            raw = bytes.fromhex(e["bplist"])
            want = to_py(e["value"])
            got = plistlib.loads(raw)
            if not same(got, want):
                print(f"FAIL {p} {e['name']}: plistlib read {got!r}, expected {want!r}")
                bad += 1
                continue
            theirs = plistlib.dumps(want, fmt=plistlib.FMT_BINARY, sort_keys=True)
            if theirs != raw:
                print(f"FAIL {p} {e['name']}: plistlib writes {theirs.hex()}")
                bad += 1
                continue
            print(f"ok   {e['name']}")
    print(f"plist_check: {n - bad}/{n} match plistlib (reader and writer)")
    return 1 if bad or n == 0 else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
