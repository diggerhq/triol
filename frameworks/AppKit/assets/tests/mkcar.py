#!/usr/bin/env python3
"""Original U12 test-fixture writer. Test configuration only.

Writes a synthetic Assets.car (BOM store + CAR blocks) and localized string
tables into OUT, and the expected lookups to OUT/vectors.json. The catalog is
built from original pixel and colour values; it is not an Apple-compiled
catalog and proves only self-consistency with the recorded format facts. The
Mac-built comparison is pending reference captures (see README).

Expectations are written out by hand per query (which rendition the Mac is
expected to pick), not computed by a selection algorithm, so the C lookup is
checked against an independent statement of intent.
"""
import json
import os
import plistlib
import struct
import sys

# ---------------------------------------------------------------- BOM store


class Bom:
    def __init__(self, damage=None):
        self.blocks = [b""]  # block 0 is the null block
        self.vars = []
        self.damage = damage  # negative fixtures: "cycle" or "badblock"

    def add(self, data):
        self.blocks.append(bytes(data))
        return len(self.blocks) - 1

    def var(self, name, block):
        self.vars.append((name, block))

    def tree(self, entries, leaf_size):
        """entries: list of (key bytes, value bytes). Builds leaves of at most
        leaf_size entries linked forward/backward, under one internal node
        when there is more than one leaf."""
        leaves = [entries[i:i + leaf_size] for i in range(0, len(entries), leaf_size)] or [[]]
        ids = []
        for chunk in leaves:
            pairs = [(self.add(v), self.add(k)) for k, v in chunk]
            ids.append((self.add(b""), pairs))  # reserve, fill below
        for i, (bid, pairs) in enumerate(ids):
            fwd = ids[i + 1][0] if i + 1 < len(ids) else 0
            if self.damage == "cycle" and i + 1 == len(ids) and len(ids) > 1:
                fwd = ids[0][0]  # last leaf links back to the first
            back = ids[i - 1][0] if i else 0
            body = struct.pack(">HHII", 1, len(pairs), fwd, back)
            if self.damage == "badblock" and len(ids) > 1 and i == 1:
                pairs = [(99999, pairs[0][1])] + pairs[1:]
            body += b"".join(struct.pack(">II", v, k) for v, k in pairs)
            self.blocks[bid] = body
        if len(ids) == 1:
            root = ids[0][0]
        else:
            # internal node: index0 = child paths block, index1 = first key of child
            body = struct.pack(">HHII", 0, len(ids), 0, 0)
            for bid, pairs in ids:
                body += struct.pack(">II", bid, pairs[0][1])
            root = self.add(body)
        return self.add(b"tree" + struct.pack(">IIIIB", 1, root, 4096, len(entries), 0))

    def bytes(self):
        out = bytearray(512)
        addrs = []
        for b in self.blocks:
            if not b:
                addrs.append((0, 0))
                continue
            addrs.append((len(out), len(b)))
            out += b
        index_off = len(out)
        out += struct.pack(">I", len(addrs))
        for a, l in addrs:
            out += struct.pack(">II", a, l)
        index_len = len(out) - index_off
        vars_off = len(out)
        out += struct.pack(">I", len(self.vars))
        for name, b in self.vars:
            n = name.encode()
            out += struct.pack(">IB", b, len(n)) + n
        vars_len = len(out) - vars_off
        out[0:32] = b"BOMStore" + struct.pack(">IIIIII", 1, len(self.blocks), index_off,
                                                index_len, vars_off, vars_len)
        return bytes(out)


def fcc(s):  # four-char code stored as a little-endian u32
    return struct.pack("<I", int.from_bytes(s.encode(), "big"))


# ---------------------------------------------------------------- CAR model

APPEARANCE, SCALE, IDIOM, SUBTYPE, GAMUT, DEPLOY, ELEMENT, PART, IDENT, LAYER, HSIZE, VSIZE = (
    7, 12, 15, 16, 24, 25, 1, 2, 17, 11, 20, 21)
TOKENS = [APPEARANCE, SCALE, IDIOM, SUBTYPE, GAMUT, DEPLOY, ELEMENT, PART, IDENT, LAYER, HSIZE, VSIZE]
APPEARANCES = {"NSAppearanceNameSystem": 0, "NSAppearanceNameDarkAqua": 1,
               "NSAppearanceNameAccessibilityHighContrastAqua": 2,
               "NSAppearanceNameAccessibilityHighContrastDarkAqua": 3}
IMAGE_PART, COLOR_PART, ELEM = 181, 220, 85


def key(ident, part, **attrs):
    vals = {ELEMENT: ELEM, PART: part, IDENT: ident}
    names = {"appearance": APPEARANCE, "scale": SCALE, "idiom": IDIOM, "subtype": SUBTYPE,
             "gamut": GAMUT}
    for k, v in attrs.items():
        vals[names[k]] = v
    return b"".join(struct.pack("<H", vals.get(t, 0)) for t in TOKENS)


def csi(name, width, height, scale, pixfmt, layout, payload, tlv=b"", colorspace=0):
    n = name.encode()[:128].ljust(128, b"\0")
    hdr = fcc("CTSI") + struct.pack("<IIIII", 1, 0, width, height, scale * 100)
    hdr += fcc(pixfmt) if pixfmt else b"\0\0\0\0"
    hdr += struct.pack("<IIHH", colorspace, 0, layout, 0) + n
    hdr += struct.pack("<IIII", len(tlv), 1, 0, len(payload))
    assert len(hdr) == 184
    return hdr + tlv + payload


def pixels(seed, w, h):
    """Premultiplied BGRA bytes: alpha >= every colour channel."""
    out = bytearray()
    for y in range(h):
        for x in range(w):
            a = 0x80 + ((seed * 29 + x * 13 + y * 7) % 0x80)
            b = (seed * 11 + x * 5) % (a + 1)
            g = (seed * 3 + y * 17) % (a + 1)
            r = (seed * 7 + x * y) % (a + 1)
            out += bytes((b, g, r, a))
    return bytes(out)


def image(name, seed, w, h, scale, compression=0, bpr=None):
    px = pixels(seed, w, h)
    tlv = b""
    data = px
    if bpr is not None:
        rows = [px[i * w * 4:(i + 1) * w * 4].ljust(bpr, b"\xee") for i in range(h)]
        data = b"".join(rows)
        tlv = struct.pack("<II", 1007, 4) + struct.pack("<I", bpr)
    celm = fcc("CELM") + struct.pack("<III", 0, compression, len(data)) + data
    return csi(name, w, h, scale, "ARGB", 12, celm, tlv), px


def color(name, space, comps):
    body = fcc("COLR") + struct.pack("<III", 1, space, len(comps))
    body += b"".join(struct.pack("<d", c) for c in comps)
    return csi(name, 0, 0, 0, None, 1009, body, colorspace=space)


def build_catalog(damage=None):
    rends, facets, px = [], [], {}

    def img(fname, ident, label, seed, w, h, scale, **kw):
        extra = {k: kw.pop(k) for k in list(kw) if k in ("compression", "bpr")}
        data, p = image(label, seed, w, h, scale, **extra)
        rends.append((key(ident, IMAGE_PART, scale=scale, **kw), data))
        px[label] = p

    def col(ident, label, space, comps, **kw):
        rends.append((key(ident, COLOR_PART, **kw), color(label, space, comps)))

    def facet(name, ident, part):
        attrs = [(ELEMENT, ELEM), (PART, part), (IDENT, ident)]
        facets.append((name.encode(), struct.pack("<HHH", 0, 0, len(attrs)) +
                       b"".join(struct.pack("<HH", a, v) for a, v in attrs)))

    facet("Badge", 1, IMAGE_PART)
    img("Badge", 1, "badge-light-1x.png", 1, 3, 2, 1)
    img("Badge", 1, "badge-light-2x.png", 2, 6, 4, 2)
    img("Badge", 1, "badge-dark-1x.png", 3, 3, 2, 1, appearance=1)
    img("Badge", 1, "badge-dark-2x.png", 4, 6, 4, 2, appearance=1)
    facet("Logo", 2, IMAGE_PART)
    img("Logo", 2, "logo-1x.png", 5, 2, 2, 1)
    img("Logo", 2, "logo-2x.png", 6, 4, 4, 2)
    facet("Accent", 3, COLOR_PART)
    col(3, "accent-light", 0, [0.0, 0.478, 1.0, 1.0])
    col(3, "accent-dark", 0, [0.039, 0.518, 1.0, 1.0], appearance=1)
    col(3, "accent-hcdark", 0, [0.251, 0.612, 1.0, 1.0], appearance=3)
    col(3, "accent-light-p3", 2, [0.0, 0.5, 0.98, 1.0], gamut=1)
    facet("Ink", 4, COLOR_PART)
    col(4, "ink", 1, [0.2, 0.75])
    facet("Packed", 5, IMAGE_PART)
    img("Packed", 5, "packed.png", 7, 2, 2, 1, compression=4)
    facet("Padded", 6, IMAGE_PART)
    img("Padded", 6, "padded.png", 8, 3, 2, 1, bpr=16)
    facet("Idioms", 7, IMAGE_PART)
    img("Idioms", 7, "idioms-universal.png", 9, 2, 1, 1)
    img("Idioms", 7, "idioms-phone.png", 10, 2, 1, 1, idiom=1)
    img("Idioms", 7, "idioms-subtype.png", 11, 2, 1, 1, subtype=568)

    bom = Bom(damage)
    hdr = fcc("CTAR") + struct.pack("<IIII", 1, 17, 0, len(rends))
    hdr += b"U12 synthetic".ljust(128, b"\0") + b"U12 synthetic".ljust(256, b"\0")
    hdr += bytes(16) + struct.pack("<IIII", 0, 2, 0, 2)
    bom.var("CARHEADER", bom.add(hdr))
    bom.var("KEYFORMAT", bom.add(fcc("kfmt") + struct.pack("<II", 0, len(TOKENS)) +
                                 b"".join(struct.pack("<I", t) for t in TOKENS)))
    bom.var("FACETKEYS", bom.tree(sorted(facets), 4))
    bom.var("RENDITIONS", bom.tree(rends, 5))
    bom.var("APPEARANCEKEYS", bom.tree(
        [(n.encode(), struct.pack("<H", i)) for n, i in sorted(APPEARANCES.items())], 8))
    return bom.bytes(), px


# ---------------------------------------------------------------- vectors

DARK = "NSAppearanceNameDarkAqua"
HCDARK = "NSAppearanceNameAccessibilityHighContrastDarkAqua"


def image_vectors(px):
    q = [  # name, appearance, scale, idiom, gamut -> expected rendition label
        ("Badge", None, 1, 0, 0, "badge-light-1x.png", 0),
        ("Badge", "NSAppearanceNameAqua", 2, 0, 0, "badge-light-2x.png", 0),
        ("Badge", DARK, 1, 0, 0, "badge-dark-1x.png", 1),
        ("Badge", DARK, 2, 0, 0, "badge-dark-2x.png", 1),
        ("Badge", DARK, 0, 0, 0, "badge-dark-2x.png", 1),
        ("Badge", None, 3, 0, 0, "badge-light-2x.png", 0),
        ("Badge", HCDARK, 2, 0, 0, "badge-dark-2x.png", 1),
        ("Badge", "NSAppearanceNameVibrantDark", 1, 0, 0, "badge-dark-1x.png", 1),
        ("Logo", DARK, 1, 0, 0, "logo-1x.png", 0),
        ("Logo", DARK, 2, 0, 0, "logo-2x.png", 0),
        ("Padded", None, 1, 0, 0, "padded.png", 0),
        ("Idioms", None, 1, 0, 0, "idioms-universal.png", 0),
        ("Idioms", None, 1, 1, 0, "idioms-phone.png", 0),
        ("Idioms", None, 1, 2, 0, "idioms-universal.png", 0),
    ]
    out = []
    for name, app, scale, idiom, gamut, label, app_id in q:
        w, h, s = {"badge-light-1x.png": (3, 2, 1), "badge-light-2x.png": (6, 4, 2),
                   "badge-dark-1x.png": (3, 2, 1), "badge-dark-2x.png": (6, 4, 2),
                   "logo-1x.png": (2, 2, 1), "logo-2x.png": (4, 4, 2), "padded.png": (3, 2, 1),
                   "idioms-universal.png": (2, 1, 1), "idioms-phone.png": (2, 1, 1)}[label]
        out.append({"kind": "image", "name": name, "appearance": app, "scale": scale,
                    "idiom": idiom, "gamut": gamut, "status": "ok", "rendition": label,
                    "width": w, "height": h, "rscale": s, "appearance_id": app_id,
                    "bgra": px[label].hex()})
    return out


def color_vectors():
    q = [
        ("Accent", None, 0, 0, [0.0, 0.478, 1.0, 1.0], 0),
        ("Accent", DARK, 0, 0, [0.039, 0.518, 1.0, 1.0], 0),
        ("Accent", HCDARK, 0, 0, [0.251, 0.612, 1.0, 1.0], 0),
        ("Accent", None, 1, 2, [0.0, 0.5, 0.98, 1.0], 0),
        ("Accent", DARK, 1, 0, [0.039, 0.518, 1.0, 1.0], 0),
        ("Ink", DARK, 0, 1, [0.2, 0.75], 0),
    ]
    return [{"kind": "color", "name": n, "appearance": a, "scale": 0, "idiom": i, "gamut": g,
             "status": "ok", "colorspace": cs, "components": comps}
            for n, a, g, cs, comps, i in q]


def error_vectors():
    e = lambda kind, name, status, what=None: {
        "kind": kind, "name": name, "appearance": None, "scale": 1, "idiom": 0, "gamut": 0,
        "status": status, "unsupported": what}
    return [e("image", "Packed", "unsupported", "car_compress_4"),
            e("image", "Missing", "not_found"), e("color", "Missing", "not_found"),
            e("image", "Accent", "wrong_kind"), e("color", "Badge", "wrong_kind")]


STRINGS_TEXT = r'''/* Original U12 fixture. */
// line comment
"greeting" = "Hello, world";
"escapes" = "tab\there\nline \"quoted\" back\\slash";
"unicode" = "caf\U00e9 \UD83D\UDE00";
unquoted_key = "bare";
"key only";
"dup" = "first";
"dup" = "second";
"octal" = "A\101";
'''
STRINGS_EXPECT = {"greeting": "Hello, world",
                  "escapes": 'tab\there\nline "quoted" back\\slash',
                  "unicode": "caf\u00e9 \U0001F600", "unquoted_key": "bare",
                  "key only": "key only", "dup": "second", "octal": "AA"}

STRINGSDICT = {
    "files_count": {"NSStringLocalizedFormatKey": "%#@files@",
                    "files": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType",
                              "NSStringFormatValueTypeKey": "ld", "zero": "No files",
                              "one": "%ld file", "other": "%ld files"}},
    "apples": {"NSStringLocalizedFormatKey": "У вас %#@n@",
               "n": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType",
                     "NSStringFormatValueTypeKey": "d", "one": "%d яблоко",
                     "few": "%d яблока", "many": "%d яблок", "other": "%d яблока"}},
    "two_vars": {"NSStringLocalizedFormatKey": "%#@a@ and %#@b@",
                 "a": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType", "other": "%d a"},
                 "b": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType", "other": "%d b"}},
    "float_val": {"NSStringLocalizedFormatKey": "%#@v@",
                  "v": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType",
                        "NSStringFormatValueTypeKey": "f", "other": "%f"}},
    "greeting": {"NSStringLocalizedFormatKey": "%#@g@",
                 "g": {"NSStringFormatSpecTypeKey": "NSStringPluralRuleType",
                       "one": "Hi one", "other": "Hi %d"}},
}

PLURALS = [
    ("files_count", "en", 0, "ok", "No files"), ("files_count", "en", 1, "ok", "1 file"),
    ("files_count", "en", 2, "ok", "2 files"), ("files_count", "fr", 1, "ok", "1 file"),
    ("files_count", "fr", 0, "ok", "No files"), ("files_count", "ja", 1, "ok", "1 files"),
    ("apples", "ru", 1, "ok", "У вас 1 яблоко"), ("apples", "ru", 3, "ok", "У вас 3 яблока"),
    ("apples", "ru", 5, "ok", "У вас 5 яблок"), ("apples", "ru", 11, "ok", "У вас 11 яблок"),
    ("apples", "ru", 21, "ok", "У вас 21 яблоко"), ("apples", "ru", 22, "ok", "У вас 22 яблока"),
    ("two_vars", "en", 1, "unsupported", "strings_multi_arg"),
    ("float_val", "en", 1, "unsupported", "strings_value_type"),
    ("files_count", "xx", 1, "unsupported", "plural_lang"),
    ("escapes", "en", 1, "wrong_kind", None), ("nope", "en", 1, "not_found", None),
]

CATEGORIES = [  # lang, n, CLDR 44 category (independently tabulated)
    ("en", 1, "one"), ("en", 0, "other"), ("en", 2, "other"), ("fr", 0, "one"), ("fr", 1, "one"),
    ("fr", 2, "other"), ("fr", 1000000, "many"), ("es", 1000000, "many"), ("pt-PT", 0, "other"),
    ("pt", 0, "one"), ("ru", 1, "one"), ("ru", 2, "few"), ("ru", 5, "many"), ("ru", 11, "many"),
    ("ru", 12, "many"), ("ru", 101, "one"), ("ru", 111, "many"), ("pl", 1, "one"),
    ("pl", 22, "few"), ("pl", 21, "many"), ("cs", 3, "few"), ("cs", 5, "other"),
    ("ar", 0, "zero"), ("ar", 2, "two"), ("ar", 103, "few"), ("ar", 111, "many"),
    ("ar", 100, "other"), ("ja", 1, "other"), ("he", 2, "two"), ("en-GB", 1, "one"),
]


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    car, px = build_catalog()
    files = {"Assets.car": car,
             "cycle.car": build_catalog("cycle")[0],
             "badblock.car": build_catalog("badblock")[0],
             "text-utf16.strings": b"\xff\xfe" + STRINGS_TEXT.encode("utf-16-le"),
             "text-utf8.strings": STRINGS_TEXT.encode(),
             "binary.strings": plistlib.dumps(STRINGS_EXPECT, fmt=plistlib.FMT_BINARY),
             "xml.strings": plistlib.dumps(STRINGS_EXPECT, fmt=plistlib.FMT_XML),
             "Localizable.stringsdict": plistlib.dumps(STRINGSDICT, fmt=plistlib.FMT_BINARY),
             "bad-semicolon.strings": b'"a" = "b"\n"c" = "d";\n',
             "bad-quote.strings": b'"a" = "b;\n',
             "bad-comment.strings": b'"a" = "b"; /* open\n',
             "bad-root.strings": plistlib.dumps(["not", "a", "dict"], fmt=plistlib.FMT_BINARY),
             "bad-odd.strings": b"\xff\xfe\x22\x00\x61"}
    for name, data in files.items():
        with open(os.path.join(out, name), "wb") as f:
            f.write(data)
    vectors = {
        "v": 0,
        "catalog": image_vectors(px) + color_vectors() + error_vectors(),
        "car_bad": ["cycle.car", "badblock.car"],
        "strings_tables": ["text-utf16.strings", "text-utf8.strings", "binary.strings",
                           "xml.strings"],
        "strings": STRINGS_EXPECT,
        "strings_fallback": [["absent", "Default", "Default"], ["absent", "", "absent"],
                             ["files_count", "", "%#@files@"],
                             ["greeting", "", "%#@g@"]],
        "strings_bad": ["bad-semicolon.strings", "bad-quote.strings", "bad-comment.strings",
                        "bad-root.strings", "bad-odd.strings"],
        "plurals": [{"key": k, "lang": l, "n": n, "status": s, "expect": x}
                    for k, l, n, s, x in PLURALS],
        "categories": [{"lang": l, "n": n, "category": c} for l, n, c in CATEGORIES],
    }
    with open(os.path.join(out, "vectors.json"), "w") as f:
        json.dump(vectors, f, indent=1, sort_keys=True, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
