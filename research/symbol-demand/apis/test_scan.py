"""Original synthetic Mach-O, BOM and metadata vectors. No app downloads."""
import json
from pathlib import Path
import plistlib
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import scan

fixture = scan.module("fixture")


def image_call(name, receiver="NSImage"):
    """One class send, with selector, class reference and msgSend GOT slot."""
    base = fixture.BASE
    data = bytearray(0x900)
    sections = []

    def add(section, offset, blob):
        data[offset:offset + len(blob)] = blob
        sections.append(struct.pack("<16s16sQQII24x", section, b"__TEXT", base + offset, len(blob), offset, 2))

    def load(rd, offset):
        return 0xF9400000 | (offset // 8 << 10) | (9 << 5) | rd

    code = [0x90000009, load(0, 0x600), load(1, 0x608), 0x91000000 | (0x700 << 10) | (9 << 5) | 2,
            load(16, 0x610), 0xD63F0200, 0xD65F03C0]
    add(b"__text", 0x400, struct.pack("<7I", *code))
    add(b"__objc_classrefs", 0x600, struct.pack("<Q", 1 << 63))
    add(b"__objc_selrefs", 0x608, struct.pack("<Q", base + 0x680))
    add(b"__got", 0x610, struct.pack("<Q", (1 << 63) + 1))
    add(b"__objc_methname", 0x680, b"imageNamed:\0")
    add(b"__cstring", 0x700, name.encode() + b"\0")
    cls = b"_OBJC_CLASS_$_" + receiver.encode() + b"\0"
    fixups = struct.pack("<9I", 0, 28, 28, 36, 2, 1, 0, 1, 1 | len(cls) << 9) + cls + b"_objc_msgSend\0"
    data.extend(fixups)
    seg = struct.pack("<II16sQQQQiiII", 0x19, 72 + 80 * len(sections), b"__TEXT", base,
                      0x4000, 0, len(data), 5, 5, len(sections), 0)
    cmds = seg + b"".join(sections) + struct.pack("<IIII", 0x80000034, 16, 0x900, len(fixups))
    data[:32] = struct.pack("<8I", 0xfeedfacf, 0x100000c, 0, 2, 2, len(cmds), 0, 0)
    data[32:32 + len(cmds)] = cmds
    return data


def asset(name):
    blocks = [b"tree" + struct.pack(">II", 1, 1), struct.pack(">HHIIII", 1, 1, 0, 0, 3, 2),
              name.encode() + b"\0", struct.pack("<5H", 0, 0, 1, 17, 42)]
    variables = struct.pack(">IIB", 1, 0, 9) + b"FACETKEYS"
    index = struct.pack(">I", len(blocks))
    offset = 32 + 4 + 8 * len(blocks)
    for block in blocks:
        index += struct.pack(">II", offset, len(block))
        offset += len(block)
    return (b"BOMStore" + struct.pack(">6I", 1, len(blocks), 32, len(index), offset, len(variables))
            + index + b"".join(blocks) + variables)


class Survey(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.allowed = scan.catalogue()

    def rows(self):
        return list(scan.scan(self.root, "fixture", self.allowed))

    def test_documents(self):
        (self.root / "Info.plist").write_bytes(plistlib.dumps({"NSImageName": "eye", "title": "globe"}))
        (self.root / "Other.plist").write_bytes(plistlib.dumps(
            {"AlternativeSymbol": "cpu", "a/b": [{"symbolName": "gearshape"}, {"imageName": 7}]}, fmt=plistlib.FMT_BINARY))
        (self.root / "extract.actionsdata").write_text(json.dumps(
            {"actions": [{"systemImageName": "globe", "image": "eye"}]}))
        self.assertCountEqual(self.rows(), [
            ("names", "eye", "fixture", "Info.plist", "Info.plist", "/NSImageName", "-"),
            ("names", "gearshape", "fixture", "plist", "Other.plist", "/a~1b/0/symbolName", "-"),
            ("names", "cpu", "fixture", "plist", "Other.plist", "/AlternativeSymbol", "-"),
            ("notes", "non-string:int", "fixture", "plist", "Other.plist", "/a~1b/1/imageName", "-"),
            ("names", "globe", "fixture", "AppIntents", "extract.actionsdata", "/actions/0/systemImageName", "-")])

    def test_receiver_and_asset_precedence(self):
        (self.root / "Wrong").write_bytes(image_call("eye", "Other"))
        (self.root / "Main").write_bytes(image_call("eye"))
        self.assertEqual(self.rows(), [("names", "eye", "fixture", "NSImage(named:)", "Main", "0x100000414", "-")])
        for name in ("eye", "MyLogo"):
            with self.subTest(name=name):
                (self.root / "Main").write_bytes(image_call(name))
                (self.root / "Assets.car").write_bytes(asset(name))
                self.assertEqual(self.rows(), [
                    ("custom", name, "fixture", "NSImage(named:)", "Main", "0x100000414", "Assets.car")])

    def test_shortcut(self):
        # Re-target the small-string materialization from x0/x1 to x3/x4.
        data = bytearray(fixture.swift_macho("eye", scan.SHORTCUT))
        for i, word in enumerate(fixture._movs(0, fixture.swift_small("eye")[0]) +
                                 fixture._movs(1, fixture.swift_small("eye")[1])):
            struct.pack_into("<I", data, fixture.TEXT_OFF + 4 * i, word + 3)
        (self.root / "Shortcut").write_bytes(data)
        (self.root / "Unrelated").write_bytes(fixture.swift_macho("eye"))
        self.assertEqual([r[:4] for r in self.rows()], [("names", "eye", "fixture", "AppShortcut")])


if __name__ == "__main__":
    unittest.main()
