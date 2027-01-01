#!/usr/bin/env python3
"""Tests for check.py: the recorded clean screen passes; each mutation is rejected."""
import json
from pathlib import Path
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402

EVIDENCE = HERE / "evidence"
GOLDEN = json.loads((HERE / "vectors" / "expect.json").read_text())["logo_sha256"]


def load():
    img = check.parse_png((EVIDENCE / "screen-clean-512.png").read_bytes())
    lines = check.serial_lines((EVIDENCE / "serial-clean-512.txt").read_text())
    return img, lines


def recorded_challenge():
    results = json.loads((EVIDENCE / "results.json").read_text())
    return next(r["challenge"] for r in results if r["case"] == "clean-512")


def with_pixels(img, changes):
    rgb = bytearray(img.rgb)
    for (x, y), c in changes.items():
        o = (y * img.width + x) * 3
        rgb[o:o + 3] = bytes([(c >> 16) & 255, (c >> 8) & 255, c & 255])
    return check.Image(img.width, img.height, bytes(rgb))


def block(x, y, scale, c):
    return {(x + dx, y + dy): c for dx in range(scale) for dy in range(scale)}


class Check(unittest.TestCase):
    def setUp(self):
        self.img, self.lines = load()

    def rejects(self, img, lines=None, prefix=""):
        with self.assertRaises(check.CheckError) as cm:
            check.analyze(img, self.lines if lines is None else lines, GOLDEN)
        self.assertTrue(str(cm.exception).startswith(prefix), str(cm.exception))

    def test_recorded_screen_passes(self):
        r = check.analyze(self.img, self.lines, GOLDEN)
        self.assertEqual(r["wordmark"], "TIROL")
        want = check.expected_serial(512, recorded_challenge())
        self.assertEqual(self.lines, want)
        self.assertEqual(r["console"], [line.upper() for line in want])

    def test_png_round_trip(self):
        again = check.parse_png(check.png_bytes(self.img))
        self.assertEqual(again.rgb, self.img.rgb)

    def test_wrong_size(self):
        small = check.Image(640, 480, self.img.rows(0, 480)[:640 * 480 * 3])
        self.rejects(small, prefix="SIZE")

    def test_blank_screen(self):
        self.rejects(check.Image(800, 600, bytes(800 * 600 * 3)), prefix="PROBE")

    def test_wrong_stride_shear(self):
        # Re-read the same bytes with a stride 16 pixels wider, as the display would.
        flat = self.img.rgb + bytes(16 * 3 * 600)
        w = (800 + 16) * 3
        sheared = b"".join(flat[y * w:y * w + 800 * 3] for y in range(600))
        self.rejects(check.Image(800, 600, sheared))

    def test_colour_shift(self):
        self.rejects(check.Image(800, 600, bytes(min(b + 1, 255) for b in self.img.rgb)), prefix="PROBE")

    def test_wordmark_letter_changed(self):
        # Ink the lower-right block of 'O' (4th letter) bottom gap: O -> not in font.
        m = check.MARK
        x = m["x"] + 3 * 6 * m["scale"]
        self.rejects(with_pixels(self.img, block(x, m["y"], m["scale"], check.SNOW)), prefix="LOGO")

    def test_logo_pixel_changed(self):
        self.rejects(with_pixels(self.img, {(120, 40): check.SUN}), prefix="LOGO_HASH")

    def test_console_glyph_changed(self):
        g = check.GRID
        # Row 0 col 6 is 'B' of BOOT; ink its top-right block to make an unknown glyph.
        x = g["x"] + 6 * 6 * g["scale"] + 4 * g["scale"]
        self.rejects(with_pixels(self.img, block(x, g["y"], g["scale"], check.TEXT)), prefix="CONSOLE")

    def test_console_block_not_uniform(self):
        g = check.GRID
        self.rejects(with_pixels(self.img, {(g["x"] + 1, g["y"] + 1): check.PANEL}), prefix="CONSOLE")

    def test_ink_between_rows(self):
        g = check.GRID
        self.rejects(with_pixels(self.img, {(g["x"] + 3, g["y"] + 15): check.TEXT}), prefix="CONSOLE")

    def test_serial_and_screen_disagree(self):
        self.rejects(self.img, self.lines[:-1], prefix="CONSOLE")
        other = list(self.lines)
        other[2] = "TIROL RAM_MIB 256"
        self.rejects(self.img, other, prefix="CONSOLE")

    def test_screen_shows_a_different_challenge(self):
        # Serial echoes another challenge than the one drawn: the screen is not this run's.
        other = list(self.lines)
        i = other.index(f"T0 DATA 1 1 {recorded_challenge()}")
        other[i] = "T0 DATA 1 1 " + bytes(16).hex()
        self.rejects(self.img, other, prefix="CONSOLE")

    def test_font_vector_rejects_duplicates(self):
        import tempfile
        text = (HERE / "vectors" / "font.txt").read_text()
        dup = text + "glyph Z\n" + "\n".join(text.split("glyph A\n")[1].split("\n")[:7]) + "\n"
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
            f.write(dup)
        try:
            with self.assertRaises(check.CheckError):
                check.load_font(Path(f.name))
        finally:
            Path(f.name).unlink()


if __name__ == "__main__":
    unittest.main()
