"""Planted fixture app for the negative control.

Original code (stdlib only). Writes a tiny `.app` tree with exactly two
known system symbol names, built from scratch (no third-party bytes):

- STORYBOARD_NAME in a compiled storyboard: a NIBArchive under
  `Base.lproj/Main.storyboardc/` holding one `NSCustomResource` whose
  catalog is "system".
- SWIFT_NAME as a Swift small-string literal passed to SwiftUI
  `Image(systemName:)`: a thin arm64 Mach-O whose `__got` slot is a chained
  bind to that import, called with `adrp/ldr/blr` after `movz/movk` put the
  literal in (x0, x1).

The same encoders serve the unit tests.
"""
import os
import struct

STORYBOARD_NAME = "fixture.storyboard"
SWIFT_NAME = "fixture.swift"  # <= 15 bytes: a Swift small string
SWIFT_IMPORT = "_$s7SwiftUI5ImageV10systemNameACSS_tcfC"
EXPECTED = {STORYBOARD_NAME: "storyboard", SWIFT_NAME: "swiftui-call"}


# ------------------------------------------------------------- NIBArchive

def _varint(n):
    out = bytearray()
    while True:
        b, n = n & 0x7F, n >> 7
        if not n:
            out.append(b | 0x80)
            return bytes(out)
        out.append(b)


def nibarchive(objects):
    """objects: [(class, [(key, value)])]; value is bytes (data), or
    ('obj', i). Returns NIBArchive bytes."""
    keys, classes, values, recs = [], [], [], []
    for cls, kv in objects:
        if cls not in classes:
            classes.append(cls)
        recs.append((classes.index(cls), len(values), len(kv)))
        for k, v in kv:
            if k not in keys:
                keys.append(k)
            if isinstance(v, bytes):
                values.append(_varint(keys.index(k)) + b"\x08" + _varint(len(v)) + v)
            else:
                values.append(_varint(keys.index(k)) + b"\x0a" + struct.pack("<I", v[1]))
    obj_b = b"".join(_varint(c) + _varint(i) + _varint(n) for c, i, n in recs)
    key_b = b"".join(_varint(len(k)) + k.encode() for k in keys)
    val_b = b"".join(values)
    cls_b = b"".join(_varint(len(c) + 1) + _varint(0) + c.encode() + b"\0" for c in classes)
    p = 18 + 32
    offs = []
    for blob in (obj_b, key_b, val_b, cls_b):
        offs.append(p)
        p += len(blob)
    head = b"NIBArchive" + struct.pack("<II", 1, 10) + struct.pack(
        "<8I", len(recs), offs[0], len(keys), offs[1], len(values), offs[2], len(classes), offs[3])
    return head + obj_b + key_b + val_b + cls_b


def symbol_nib(name):
    return nibarchive([
        ("NSCustomResource", [("NSCatalogName", ("obj", 1)), ("NSResourceName", ("obj", 2))]),
        ("NSString", [("NS.bytes", b"system")]),
        ("NSString", [("NS.bytes", name.encode())]),
    ])


# ------------------------------------------------------------------ Mach-O

BASE = 0x100000000
TEXT_OFF = 0x400   # __text file offset (= vmaddr - BASE)
GOT_VM = BASE + 0x4000
GOT_OFF = 0x800
FIX_OFF = 0x900


def _movs(rd, v):
    out = [0xD2800000 | (v & 0xFFFF) << 5 | rd]
    for hw in range(1, 4):
        part = (v >> (16 * hw)) & 0xFFFF
        if part:
            out.append(0xF2800000 | hw << 21 | part << 5 | rd)
    return out


def swift_small(s):
    raw = s.encode()
    assert len(raw) <= 15
    raw = raw.ljust(15, b"\0")
    w0, w1 = struct.unpack("<QQ", raw + b"\0")
    return w0, w1 | (0xE0 | len(s.encode())) << 56


def swift_macho(name, imported=SWIFT_IMPORT):
    """Thin arm64 Mach-O that calls `imported` with Swift literal `name`."""
    w0, w1 = swift_small(name)
    pc = BASE + TEXT_OFF
    code = _movs(0, w0) + _movs(1, w1)
    adrp_pc = pc + 4 * len(code)
    delta = ((GOT_VM >> 12) - (adrp_pc >> 12)) & 0x1FFFFF
    code += [0x90000000 | (delta & 3) << 29 | (delta >> 2) << 5 | 16,  # adrp x16, got
             0xF9400000 | 0 << 10 | 16 << 5 | 16,                     # ldr x16, [x16]
             0xD63F0000 | 16 << 5,                                     # blr x16
             0xD65F03C0]                                               # ret
    text = struct.pack(f"<{len(code)}I", *code)

    syms = b"\0" + imported.encode() + b"\0"
    imports = struct.pack("<I", 1 | 1 << 9)  # lib ordinal 1, name at offset 1
    fix = struct.pack("<7I", 0, 28, 28, 32, 1, 1, 0) + imports + syms

    def sect(name, seg, addr, size, off):
        return struct.pack("<16s16sQQIIIIIIII", name.encode(), seg.encode(), addr, size, off, 2, 0, 0, 0, 0, 0, 0)

    seg_text = struct.pack("<II16sQQQQiiII", 0x19, 72 + 80, b"__TEXT", BASE, 0x4000, 0, TEXT_OFF + len(text), 5, 5, 1, 0) \
        + sect("__text", "__TEXT", pc, len(text), TEXT_OFF)
    seg_data = struct.pack("<II16sQQQQiiII", 0x19, 72 + 80, b"__DATA_CONST", GOT_VM, 0x4000, GOT_OFF, 8, 3, 3, 1, 0) \
        + sect("__got", "__DATA_CONST", GOT_VM, 8, GOT_OFF)
    lc_fix = struct.pack("<IIII", 0x80000034, 16, FIX_OFF, len(fix))
    cmds = seg_text + seg_data + lc_fix
    head = struct.pack("<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, 2, 3, len(cmds), 0, 0)
    out = bytearray(FIX_OFF + len(fix))
    out[:len(head) + len(cmds)] = head + cmds
    out[TEXT_OFF:TEXT_OFF + len(text)] = text
    out[GOT_OFF:GOT_OFF + 8] = struct.pack("<Q", 1 << 63)  # chained bind, ordinal 0
    out[FIX_OFF:] = fix
    return bytes(out)


def plant(root):
    """Write the fixture app under root; returns its path."""
    app = os.path.join(root, "Fixture.app", "Contents")
    sb = os.path.join(app, "Resources", "Base.lproj", "Main.storyboardc")
    os.makedirs(sb)
    os.makedirs(os.path.join(app, "MacOS"))
    with open(os.path.join(app, "Info.plist"), "w") as f:
        f.write('<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>'
                "<key>CFBundleExecutable</key><string>Fixture</string></dict></plist>\n")
    with open(os.path.join(sb, "ViewController.nib"), "wb") as f:
        f.write(symbol_nib(STORYBOARD_NAME))
    with open(os.path.join(app, "MacOS", "Fixture"), "wb") as f:
        f.write(swift_macho(SWIFT_NAME))
    return os.path.dirname(app)
