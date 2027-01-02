"""Q03-1 Linux shaping oracle. All input spans below use Unicode code points."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import urllib.request

# Name, face file, units per em, text, spans in visual order. The bidi case
# is a single attributed string with an embedded LTR run in an RTL paragraph.
CASES = [
    ("latin", "DejaVuSans.ttf", 2048, "AV office", [(0, 9, "ltr")]),
    ("arabic", "NotoSansArabic-Regular.ttf", 1000, "السلام", [(0, 6, "rtl")]),
    ("hebrew", "NotoSansHebrew-Regular.ttf", 1000, "שָׁלוֹם", [(0, 7, "rtl")]),
    ("devanagari", "NotoSansDevanagari-Regular.ttf", 1000, "नमस्ते", [(0, 6, "ltr")]),
    ("thai", "NotoSansThai-Regular.ttf", 1000, "เก้า", [(0, 4, "ltr")]),
    ("han", "NotoSansSC-Regular.otf", 1000, "山水画", [(0, 3, "ltr")]),
    ("hangul", "NotoSansKR-Regular.otf", 1000, "한글", [(0, 4, "ltr")]),
    ("emoji", "NotoEmoji-Regular.ttf", 2048, "👩‍💻🚀", [(0, 4, "ltr")]),
    ("marks", "NotoSans-Regular.ttf", 1000, "x\u0323\u0301y", [(0, 4, "ltr")]),
    ("bidi", "DejaVuSans.ttf", 2048, "אבABCגד",
     [(5, 7, "rtl"), (2, 5, "ltr"), (0, 2, "rtl")]),
]


def fetch(out):
    fonts = out / "fonts"
    fonts.mkdir()
    for item in json.loads(Path("fonts.json").read_text())["fonts"]:
        with urllib.request.urlopen(item["url"], timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != item["sha256"]:
            sys.exit("font digest mismatch: " + item["file"])
        target = fonts / item["file"]
        if "member" in item:
            package = out / "dejavu.deb"
            package.write_bytes(data)
            subprocess.run(["dpkg-deb", "-x", package, out / "deb"], check=True)
            (out / "deb" / item["member"]).rename(target)
        else:
            target.write_bytes(data)
    return fonts


def utf16(text):
    return len(text.encode("utf-16-le")) // 2


def reference(fonts, case, feature="kern=1"):
    name, face, size, text, spans = case
    runs = []
    for start, end, direction in spans:
        rows = json.loads(subprocess.check_output([
            "hb-shape", "--output-format=json", "--no-glyph-names",
            "--cluster-level=2", "--language=en", "--direction=" + direction,
            "--features=" + feature, fonts / face, text[start:end]]))
        if not rows or any(g["g"] == 0 for g in rows):
            sys.exit(f"{name}: missing glyph")
        runs.append(dict(font=Path(face).stem, size=size, rtl=direction == "rtl",
                         range=[utf16(text[:start]), utf16(text[start:end])],
                         glyphs=[g["g"] for g in rows],
                         idx=[utf16(text[:start + g["cl"]]) for g in rows],
                         adv=[[g["ax"], g["ay"]] for g in rows]))
    return dict(case=name, runs=runs)


def observe(binary, fonts, cases):
    corpus = fonts.parent / "input.txt"
    corpus.write_text("".join(
        f"case {name}\np font={Path(face).stem}@{size} | {text}\nend\n"
        for name, face, size, text, _ in cases), encoding="utf-8")
    return json.loads(subprocess.check_output([binary, corpus, fonts]))


def compare(expected, observed):
    if len(expected) != len(observed):
        raise ValueError("case count")
    for case, got in zip(expected, observed):
        name = case["case"]
        if name != got["case"] or len(case["runs"]) != len(got["runs"]):
            raise ValueError(f"{name}: case order or run count")
        for i, (want, run) in enumerate(zip(case["runs"], got["runs"])):
            for key, value in want.items():
                if run[key] != value:
                    raise ValueError(f"{name} run {i} {key}: expected {value}, got {run[key]}")


def verify(out):
    fonts = fetch(out)
    fresh = dict(v=0, cases=[reference(fonts, case) for case in CASES])
    if sys.argv[1] == "--reference":
        print('{"v": 0, "cases": [')
        print(",\n".join("  " + json.dumps(row) for row in fresh["cases"]))
        print("]}")
        return
    golden = json.loads(Path("golden.json").read_text())
    if fresh != golden:
        compare(golden["cases"], fresh["cases"])
        sys.exit("reference schema mismatch")
    print("PASS hb-shape reproduces golden.json")
    actual = observe(out / "ct_dump", fonts, CASES)
    compare(golden["cases"], actual)
    for case in actual:
        print("PASS CTLine", case["case"], len(case["runs"]), "run(s)")

    # A crash or unrelated mismatch is not a successful negative control.
    off = observe(out / "no_kern", fonts, CASES[:1])
    compare([reference(fonts, CASES[0], "kern=0")], off)
    try:
        compare(golden["cases"][:1], off)
    except ValueError as error:
        if not str(error).startswith("latin run 0 adv:"):
            raise
        print("PASS rejected kern=0:", error)
    else:
        sys.exit("kern=0 unexpectedly matched")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(tmp if sys.argv[1] == "--reference" else sys.argv[1]))
