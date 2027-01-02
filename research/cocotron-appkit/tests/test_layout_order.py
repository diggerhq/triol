"""Minimal, unsigned ARM64 command fixtures for layout load direction."""
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.layout_order import FD, LAYOUT, check_pair, foundation_upward, probe


def dylib(*loads):
    commands = bytearray()
    for cmd, name in [(13, LAYOUT), *loads]:
        path = name.encode() + b"\0"
        path += bytes(-len(path) % 8)
        commands += struct.pack("<6I", cmd, 24 + len(path), 24, 0, 0, 0) + path
    return struct.pack("<8I", 0xfeedfacf, 0x100000c, 0, 6, len(loads)+1,
                       len(commands), 0, 0) + commands


class LayoutOrder(unittest.TestCase):
    def test_only_first_load_changes(self):
        original = dylib((12, FD), (12, "/usr/lib/Other"))
        upward = foundation_upward(original)
        self.assertEqual(upward, dylib((0x80000023, FD), (12, "/usr/lib/Other")))
        self.assertEqual(probe.macho.read(upward)["dylibs"][0]["kind"], "upward")

    def test_wrong_edge(self):
        for image in (dylib(), dylib((12, FD), (12, FD)), dylib((0x80000023, FD)),
                      dylib((12, "/usr/lib/Other"), (12, FD))):
            with self.assertRaises(ValueError):
                foundation_upward(image)

    def test_linker_pair(self):
        other = "/usr/lib/Other"
        normal = dylib((12, other), (12, FD))
        upward = dylib((12, other), (0x80000023, FD))
        check_pair(normal, upward)
        for wrong in (normal, upward + b"x", upward[:-1], b"x" + upward[1:],
                      dylib((0x80000023, other), (12, FD)), dylib((12, other), (13, FD))):
            with self.assertRaises(ValueError):
                check_pair(normal, wrong)
