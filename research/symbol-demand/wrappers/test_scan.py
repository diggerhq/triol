"""Original, in-memory arm64 Mach-O fixtures. No assembler or SDK."""
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from scan import Scan, calls, macho
import fixture

RET = 0xd65f03c0
BASE = fixture.BASE


def adr(pc, rd, dest):
    imm = (dest - pc) & 0x1fffff
    return 0x10000000 | (imm & 3) << 29 | (imm >> 2) << 5 | rd


def bl(pc, dest):
    return 0x94000000 | ((dest - pc) // 4 & 0x3ffffff)


def send(pc, ref=0x600):
    return [adr(pc, 1, ref), 0xf9400021, adr(pc+8, 16, 0x4000),
            0xf9400210, 0xd63f0200, RET]


def image(code, method=False):
    data = bytearray(fixture.swift_macho("unused", "_objc_msgSend"))
    data.extend(bytes(0x2000))
    # Extend the fixture's second segment with selector refs, compact method
    # list, two strings and one 32-slot pointer table.
    extra = [(b"__objc_selrefs", 0x600, 16), (b"__objc_methname", 0x620, 96),
             (b"__objc_methlist", 0x690, 24 if method else 0),
             (b"__cstring", 0x700, 32), (b"__const", 0x1000, 256)]
    seg = 32 + 152
    end = seg + 152
    data[end+400:end+416] = data[end:end+16]
    struct.pack_into("<I", data, 20, 320+400)
    struct.pack_into("<I", data, seg+4, 152+400)
    struct.pack_into("<I", data, seg+64, 6)
    for j, (name, addr, size) in enumerate(extra):
        struct.pack_into("<16s16sQQIIIIIIII", data, end+j*80, name, b"__DATA_CONST",
                         BASE+addr, size, addr, 2, 0, 0, 0, 0, 0, 0)
    struct.pack_into("<Q", data, 32+72+40, len(code)*4)
    struct.pack_into(f"<{len(code)}I", data, 0x400, *code)
    struct.pack_into("<QQ", data, 0x600, BASE+0x620, BASE+0x660)
    struct.pack_into("<64s16s", data, 0x620, calls.OBJC_SELECTORS[0], b"wrap:")
    if method:
        struct.pack_into("<IIiii", data, 0x690, 0x8000000c, 1, 0x608-0x698, 0, 0x400-0x6a0)
    struct.pack_into("<16s16s", data, 0x700, b"sun", b"moon")
    struct.pack_into("<QQ", data, 0x1000, BASE+0x700, BASE+0x710)
    return Scan(calls.Image(bytes(data), macho))


class TestScan(unittest.TestCase):
    def test_selector(self):
        code = send(0x400) + [adr(0x418, 2, 0x700)] + send(0x41c, 0x608)
        self.assertEqual(list(image(code, True).evidence()),
                         [((BASE+0x410, BASE+0x42c), "wrapper+literal", "sun")])
        self.assertIsNone(list(image(code).evidence())[0][2])

    def test_csel(self):
        code = [adr(0x400, 8, 0x700), adr(0x404, 9, 0x710),
                0x9a890102] + send(0x40c)
        self.assertEqual([n for _, _, n in image(code).evidence()], ["sun", "moon"])
        code[1] = 0xaa0303e9  # mov x9,x3 (unknown)
        self.assertEqual([n for _, _, n in image(code).evidence()], [None])

    def test_swift_csel(self):
        data = bytearray(fixture.swift_macho("sun"))
        sun, high = fixture.swift_small("sun")
        sky, _ = fixture.swift_small("sky")
        code = (fixture._movs(8, sun) + fixture._movs(9, sky) + [0x9a890100]
                + fixture._movs(1, high) + send(0x400, 0x600)[2:])
        # Address the SwiftUI import via the GOT, relative to the new call.
        code[-4] = adr(0x400 + (len(code)-4)*4, 16, 0x4000)
        struct.pack_into("<Q", data, 32+72+40, len(code)*4)
        struct.pack_into(f"<{len(code)}I", data, 0x400, *code)
        scan = Scan(calls.Image(bytes(data), macho))
        self.assertEqual([n for _, _, n in scan.evidence()], ["sun", "sky"])

    def test_depth(self):
        code = [0xaa0003e2] + send(0x404) + [0xaa0303e0, bl(0x420, 0x400), RET,
                                          adr(0x428, 3, 0x710), bl(0x42c, 0x41c), RET]
        self.assertEqual(list(image(code).evidence(2))[0][2], "moon")
        self.assertEqual(list(image(code).evidence(1))[0][1:], ("depth-limit", None))

    def test_picker(self):
        # lsr/cmp/b.hi, adrp/add, scaled ldr, ret, nil exit
        code = [0xd345fc08, 0xf100011f, 0x540000a8, 0xb0000008, 0x91000108,
                0xf8607900, RET, 0xd2800000, RET, 0x52800020, bl(0x428, 0x400),
                0xaa0003e2] + send(0x430)
        self.assertEqual(list(image(code).evidence())[0][2], "moon")
        code[9] = 0x52800400  # index 32, one past the bound
        self.assertEqual(list(image(code).evidence())[0][2], None)


if __name__ == "__main__":
    unittest.main()
