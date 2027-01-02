"""Independent model of the XPC message bytes (L14), written from Darling libxpc's
serializer (third_party/darling-libxpc/src/serialization.m and the objects'
serialize: methods) and <mach/message.h> field layout, not from the Rust code.
Builds the same messages as tests/vectors.rs and compares with vectors/v0.json.
Run: python3 -I vectors/model.py [vectors/v0.json]"""
import json
import struct
import sys

MAGIC, VERSION = 0x40585043, 5
T = dict(null=0x1000, bool=0x2000, int64=0x3000, uint64=0x4000, double=0x5000,
         date=0x7000, data=0x8000, string=0x9000, uuid=0xa000, fd=0xb000,
         array=0xe000, dict=0xf000, endpoint=0x12000)
MOVE_RECEIVE, COPY_SEND, MAKE_SEND, MOVE_SEND_ONCE, MAKE_SEND_ONCE = 16, 19, 20, 18, 21
ID_CHECKIN, ID_MESSAGE, ID_ASYNC_REPLY = 0x77303074, 0x10000000, 0x20000000
SVC, REPLY, A, B = 0x103, 0x207, 0x40F, 0x513


def pad(b):
    return b + b"\0" * (-len(b) % 4)


def u32(v):
    return struct.pack("<I", v & 0xFFFFFFFF)


def u64(v):
    return struct.pack("<Q", v & 0xFFFFFFFFFFFFFFFF)


class Ser:
    def __init__(self):
        # ports grouped by disposition 16..21, emitted group by group
        self.groups = {d: [] for d in range(16, 22)}

    def obj(self, o):
        kind, v = o
        t = u32(T[kind])
        if kind == "null":
            return t
        if kind == "bool":
            return t + u32(1 if v else 0)
        if kind in ("int64", "uint64", "date"):
            return t + u64(v)
        if kind == "double":
            return t + struct.pack("<d", v)
        if kind == "data":
            return t + u32(len(v)) + pad(bytes(v))
        if kind == "string":
            return t + u32(len(v) + 1) + pad(v + b"\0")
        if kind == "uuid":
            return t + v
        if kind in ("fd", "endpoint"):
            self.groups[COPY_SEND].append(v)
            return t
        if kind == "array":
            body = u32(len(v)) + b"".join(self.obj(x) for x in v)
            return t + u32(len(body)) + body
        if kind == "dict":
            body = u32(len(v)) + b"".join(pad(k + b"\0") + self.obj(x) for k, x in v)
            return t + u32(len(body)) + body
        raise ValueError(kind)

    def ports(self):
        out = []
        for d in range(16, 22):
            assert len(self.groups[d]) <= 1, "OOL ports not modelled"
            out += [(n, d) for n in self.groups[d]]
        return out


def mach(remote, rdisp, local, ldisp, msg_id, payload, ports):
    bits = rdisp | (ldisp << 8) | (0x80000000 if ports else 0)
    body = b""
    if ports:
        body += u32(len(ports))
        for name, disp in ports:
            # mach_msg_port_descriptor_t: name, pad1, pad2:16 disposition:8 type:8
            body += u32(name) + u32(0) + u32(disp << 16)
    body += payload
    size = 24 + len(body)
    return u32(bits) + u32(size) + u32(remote) + u32(local) + u32(0) + u32(msg_id) + body


def message(remote, rdisp, local, ldisp, msg_id, entries):
    s = Ser()
    payload = u32(MAGIC) + u32(VERSION) + s.obj(("dict", entries))
    return mach(remote, rdisp, local, ldisp, msg_id, payload, s.ports())


def build():
    out = {}
    out["checkin"] = mach(SVC, COPY_SEND, 0, 0, ID_CHECKIN, b"",
                          [(A, MOVE_RECEIVE), (B, MAKE_SEND)])
    out["request_with_reply"] = message(SVC, COPY_SEND, REPLY, MAKE_SEND_ONCE, ID_MESSAGE, [
        (b"n", ("int64", 41)), (b"s", ("string", b"hello")), (b"data", ("data", [1, 2, 3, 4, 5]))])
    out["reply"] = message(REPLY, MOVE_SEND_ONCE, 0, 0, ID_ASYNC_REPLY, [
        (b"seen", ("bool", True)), (b"n", ("int64", 42))])
    out["fd"] = message(SVC, COPY_SEND, 0, 0, ID_MESSAGE, [(b"fd", ("fd", A))])
    out["endpoint"] = message(REPLY, MOVE_SEND_ONCE, 0, 0, ID_ASYNC_REPLY,
                              [(b"ep", ("endpoint", B))])
    out["types"] = message(SVC, COPY_SEND, 0, 0, ID_MESSAGE, [
        (b"null", ("null", None)), (b"b", ("bool", False)), (b"u", ("uint64", 7)),
        (b"d", ("double", -0.5)), (b"date", ("date", -1)),
        (b"uuid", ("uuid", b"0123456789abcdef")),
        (b"arr", ("array", [("string", b""), ("dict", [(b"k", ("int64", -1))])]))])
    return out


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else "vectors/v0.json"
    pinned = json.load(open(path))
    assert pinned["v"] == 0
    want = build()
    got = {m["name"]: m for m in pinned["messages"]}
    assert sorted(got) == sorted(want), (sorted(got), sorted(want))
    bad = 0
    for name, b in want.items():
        m = got[name]
        if m["hex"] != b.hex() or m["len"] != len(b):
            print("MISMATCH", name, "\n model ", b.hex(), "\n pinned", m["hex"])
            bad += 1
    print(f"model.py: {len(want) - bad}/{len(want)} messages match")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
