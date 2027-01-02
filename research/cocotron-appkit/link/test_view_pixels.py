"""Exercise the QMP comparison without a guest or SDK."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.view_pixels import check


class PixelTests(unittest.TestCase):
    def test_frame(self):
        header = b"P6\n800 600\n255\n"
        data = bytearray(header + bytes((29, 43, 54)) * 480000)
        with self.assertRaises(ValueError):
            check(data)
        for y in range(200):
            for x in range(320):
                rgb = (255, 0, 0) if x < 97 and y >= 137 else (
                    (0, 255, 0) if x >= 209 and y < 41 else (0, 0, 255))
                pos = len(header) + ((446 - 2*y) * 800 + 64 + 2*x) * 3
                for off in (pos, pos + 2400):
                    data[off:off+6] = bytes(rgb) * 2
        check(data)
        with self.assertRaises(ValueError):
            check(data[:-1])
        for index in (0, len(header), len(header) + (48*800 + 64)*3, len(data)-1):
            data[index] ^= 1
            with self.assertRaises(ValueError):
                check(data)
            data[index] ^= 1


if __name__ == "__main__":
    unittest.main()
