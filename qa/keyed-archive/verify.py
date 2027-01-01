"""Original wire vectors generated independently of the N05 executable."""
import plistlib
import struct
import subprocess
import sys
from plistlib import UID


def encode(value):
    return plistlib.dumps(value, fmt=plistlib.FMT_BINARY, sort_keys=False)


def archive(objects, root=1):
    return {"$version": 100000, "$archiver": "NSKeyedArchiver",
            "$top": {"root": UID(root)}, "$objects": ["$null", *objects]}


def collection(refs, cls=3, name="NSMutableArray"):
    return archive([{"NS.objects": [UID(i) for i in refs], "$class": UID(cls)},
                    "leaf", {"$classname": name, "$classes": [name, "NSArray", "NSObject"]}])


def raw(body, offsets=(8,), count=None, table=None):
    # One-byte offsets and references. Root is object zero.
    return (b"bplist00" + body + bytes(offsets) +
            struct.pack(">6xBBQQQ", 1, 1, len(offsets) if count is None else count,
                        0, 8 + len(body) if table is None else table))


def vectors():
    for name, value in {
        "scalars": [False, True, -7, 256, 1.25, b"\x00\xff", "snow ☃", UID(256)],
        "wide-table": list(range(300)),
    }.items():
        yield name, "plist", encode(value), 0

    for name, value in {
        "string": archive(["hello"]),
        "shared": collection([2, 2]),
        "uid-cycle": collection([2, 1]),
    }.items():
        yield name, "rearchive", encode(value), 0

    for name, value in {
        "wrong-archiver": {**archive(["x"]), "$archiver": "Other"},
        "wrong-version": {**archive(["x"]), "$version": 1},
        "bad-top": {**archive(["x"]), "$top": []},
        "bad-objects": {**archive(["x"]), "$objects": {}},
    }.items():
        yield name, "unarchive", encode(value), 3840

    for name, value in {
        "integer-root": {**archive(["x"]), "$top": {"root": 1}},
        "past-end": archive(["x"], 2),
        "wide-uid": archive(["x"], 2**32 + 1),
        "bad-member": collection([2, 4]),
        "bad-class": collection([2], cls=4),
        "unknown-class": collection([2], name="NoSuchClass"),
    }.items():
        yield name, "unarchive", encode(value), 4864

    yield "raw-bool", "plist", raw(b"\x09"), 0
    maximum = 2**64 - 1
    for name, data in {
        "self": raw(b"\xa1\x00"),
        "mutual": raw(b"\xa1\x01\xa1\x00", (8, 10)),
        "bad-ref": raw(b"\xa1\x01"),
        "offset-header": raw(b"\x09", (7,)),
        "offset-table": raw(b"\x09", (9,)),
        "table-past-end": raw(b"\x09", table=maximum),
        "object-count": raw(b"\x09", count=maximum),
        "array-count": raw(b"\xaf\x13" + b"\xff" * 8),
        "dict-count": raw(b"\xdf\x13" + b"\xff" * 8),
    }.items():
        yield name, "plist", data, 3840


class AcceptedMalformed(Exception):
    pass


def grade(reader, name, mode, data, error):
    result = reader(mode, data)
    if error:
        if result.returncode == 0:
            raise AcceptedMalformed(f"{name}: accepted malformed input")
        if (result.returncode != 1 or result.stdout or
                not result.stderr.startswith(f"error {error}: ".encode())):
            raise RuntimeError(f"{name}: expected {error}, got {result}")
    elif result.returncode or result.stderr or result.stdout != data:
        raise RuntimeError(f"{name}: expected identical bytes, got {result}")


def main():
    cases = list(vectors())
    if sys.argv[1:] == ["--vectors"]:
        import json
        print(json.dumps({"v": 0, "cases": [
            dict(name=n, mode=m, hex=b.hex(), error=e) for n, m, b, e in cases
        ]}, sort_keys=True))
        return

    def reader(mode, data):
        return subprocess.run([sys.argv[1], mode], input=data, capture_output=True, timeout=5)

    for case in cases:
        grade(reader, *case)
        print("PASS", case[0], case[3] or "byte-identical")

    # Deliberately faulty reader narrows the root UID before lookup.
    def narrowing_reader(mode, data):
        value = plistlib.loads(data)
        value["$top"]["root"] = UID(value["$top"]["root"].data & 0xffffffff)
        return reader(mode, encode(value))

    try:
        grade(narrowing_reader, *next(c for c in cases if c[0] == "wide-uid"))
    except AcceptedMalformed as exc:
        print("PASS caught narrowing reader:", exc)
    else:
        sys.exit("FAIL narrowing reader escaped detection")


if __name__ == "__main__":
    main()
