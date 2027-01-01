"""System symbol names in compiled nibs and storyboards.

Original code (stdlib only). Interface Builder compiles an image that uses a
system symbol to an `NSCustomResource` whose `NSCatalogName` is "system" and
whose `NSResourceName` is the symbol name. Two encodings are read:

- NIBArchive (magic "NIBArchive"): the format facts come from public
  community descriptions of the format and were checked by parsing every
  NIBArchive in the pinned corpus without error. Header: magic, two u32, then
  eight u32 (object count/offset, key count/offset, value count/offset,
  class-name count/offset). Varints are 7-bit little-endian groups, the last
  byte marked by bit 7. Values are (key varint, type byte, payload); type 10
  is an object reference (u32), type 8 is data (varint length + bytes).
  Strings are NSString objects with an `NS.bytes` data value.
- NSKeyedArchiver binary plists (`$objects` with `$class` UIDs), read with
  plistlib.

A nib under a `.storyboardc` directory is reported as kind `storyboard`,
any other nib as `nib`.
"""
import plistlib
import struct

MAGIC = b"NIBArchive"


class NibError(ValueError):
    pass


def _varint(b, p):
    v = s = 0
    while True:
        if p >= len(b):
            raise NibError("varint past end")
        c = b[p]
        p += 1
        v |= (c & 0x7F) << s
        s += 7
        if c & 0x80:
            return v, p
        if s > 63:
            raise NibError("varint too long")


def parse_nibarchive(b):
    """[(class_name, [(key, value)])]; object references are ('obj', index)."""
    if b[:10] != MAGIC or len(b) < 50:
        raise NibError("not a NIBArchive")
    oc, oo, kc, ko, vc, vo, cc, co = struct.unpack_from("<8I", b, 18)
    keys, p = [], ko
    for _ in range(kc):
        n, p = _varint(b, p)
        keys.append(b[p:p + n].decode("utf-8", "replace"))
        p += n
    classes, p = [], co
    for _ in range(cc):
        n, p = _varint(b, p)
        extra, p = _varint(b, p)
        p += 4 * extra
        classes.append(b[p:p + n].rstrip(b"\0").decode("utf-8", "replace"))
        p += n
    values, p = [], vo
    for _ in range(vc):
        k, p = _varint(b, p)
        if k >= len(keys) or p >= len(b):
            raise NibError("bad value key")
        t = b[p]
        p += 1
        if t <= 3:
            n = 1 << t
            v = int.from_bytes(b[p:p + n], "little", signed=True)
            p += n
        elif t in (4, 5):
            v = t == 4
        elif t == 6:
            v = struct.unpack_from("<f", b, p)[0]
            p += 4
        elif t == 7:
            v = struct.unpack_from("<d", b, p)[0]
            p += 8
        elif t == 8:
            n, p = _varint(b, p)
            v = b[p:p + n]
            p += n
        elif t == 9:
            v = None
        elif t == 10:
            v = ("obj", struct.unpack_from("<I", b, p)[0])
            p += 4
        else:
            raise NibError(f"unknown value type {t}")
        values.append((keys[k], v))
    objs, p = [], oo
    for _ in range(oc):
        c, p = _varint(b, p)
        vi, p = _varint(b, p)
        n, p = _varint(b, p)
        if c >= len(classes) or vi + n > len(values):
            raise NibError("bad object record")
        objs.append((classes[c], values[vi:vi + n]))
    return objs


def _nibarchive_names(b):
    objs = parse_nibarchive(b)

    def string(v):
        if isinstance(v, tuple) and v[1] < len(objs):
            cls, kv = objs[v[1]]
            data = dict(kv).get("NS.bytes")
            if cls in ("NSString", "NSMutableString", "NSLocalizableString") and isinstance(data, bytes):
                return data.decode("utf-8", "replace")
        return None

    out = []
    for cls, kv in objs:
        if cls == "NSCustomResource":
            d = dict(kv)
            if string(d.get("NSCatalogName")) == "system":
                name = string(d.get("NSResourceName"))
                if name:
                    out.append(name)
    return out


def _keyed_names(b):
    try:
        top = plistlib.loads(b)
    except Exception:
        return []
    if not isinstance(top, dict) or not isinstance(top.get("$objects"), list):
        return []
    objs = top["$objects"]

    def deref(v):
        if isinstance(v, plistlib.UID) and v.data < len(objs):
            return objs[v.data]
        return v

    out = []
    for o in objs:
        if not isinstance(o, dict) or "$class" not in o:
            continue
        cls = deref(o["$class"])
        if isinstance(cls, dict) and cls.get("$classname") == "NSCustomResource":
            if deref(o.get("NSCatalogName")) == "system":
                name = deref(o.get("NSResourceName"))
                if isinstance(name, str) and name:
                    out.append(name)
    return out


def names(data):
    """System symbol names referenced by one compiled nib file's bytes."""
    if data[:10] == MAGIC:
        return _nibarchive_names(data)
    if data[:8] == b"bplist00":
        return _keyed_names(data)
    return []


def is_nib_path(rel):
    parts = rel.split("/")
    return any(p.endswith((".nib", ".storyboardc")) for p in parts)


def kind(rel):
    return "storyboard" if ".storyboardc/" in rel else "nib"
