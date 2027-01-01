"""Grade live CT+CG output against a fresh oracle and the frozen CT+CG pair."""
import json
import sys
from pathlib import Path

from PIL import Image, ImageChops

work = Path(sys.argv[1])
size = (640, 160)


def layout(mode):
    face, *rows = (work / f"{mode}.txt").read_text().splitlines()
    return {"v": 0, "font": face, "glyphs": [
        [int(g), float(x), float(y)] for g, x, y in map(str.split, rows)
    ]}


def bitmap(mode):
    data = (work / f"{mode}.rgba").read_bytes()
    if len(data) != 640 * 160 * 4:
        raise ValueError(f"{mode}: wrong RGBA length")
    return Image.frombytes("RGBA", size, data)


def grade(mode, expected, oracle):
    actual = layout(mode)
    errors = set()
    if actual["font"] != expected["font"]:
        errors.add("font")
    if [g[0] for g in actual["glyphs"]] != [g[0] for g in expected["glyphs"]]:
        errors.add("glyph_ids")
    if [g[1:] for g in actual["glyphs"]] != [g[1:] for g in expected["glyphs"]]:
        errors.add("positions")
    diff = ImageChops.difference(bitmap(mode), oracle)
    peak = max(hi for lo, hi in diff.getextrema())
    if peak > 16:
        errors.add("pixels")
    print(f"{mode}: peak={peak}/255 failures={sorted(errors)}")
    return errors


expected = layout("reference")
oracle = Image.open(work / "reference.png").convert("RGBA")
if oracle.size != size or oracle.getchannel("R").getextrema() != (0, 255):
    sys.exit("invalid reference image")
if grade("normal", expected, oracle):
    sys.exit("live comparison failed")
if json.loads(Path("positions.json").read_text()) != layout("normal"):
    sys.exit("frozen layout mismatch")
golden = Image.open("golden.png")
if golden.mode != "RGBA" or golden.size != size or golden.tobytes() != bitmap("normal").tobytes():
    sys.exit("frozen RGBA mismatch")
for mode, required in [("unkerned", "positions"), ("shift", "pixels"), ("fallback", "font")]:
    failures = grade(mode, expected, oracle)
    if required not in failures or (mode == "shift" and failures != {"pixels"}):
        sys.exit(f"{mode}: expected {required} failure")
print("PASS Q03-2 host comparison and controls")
