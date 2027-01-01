#!/usr/bin/env python3
"""Grade harness output against frozen reference PNGs with the E03 comparator.

usage: grade.py REFDIR RAWDIR OUTJSON [--negative SCENE,SCENE,...]

RAWDIR holds NAME.rgba files from tests/harness (premultiplied RGBA8). Each is
converted to straight RGBA, written next to it as NAME.png, and compared with
REFDIR/NAME.png by qa/visual/compare.py at its default tolerance (delta 2.0,
edge_min 10, aa_ratio 0.35, max_bad 0). A diff image is written as
NAME.diff.png.

Positive mode: exit 0 only if every reference scene passes.
--negative: the run is a deliberate fault (even-odd/winding swap). Exit 0 only
if every listed scene FAILS the comparator; the comparator must be able to see
the fault. Original code (Q01)."""
import hashlib
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", ".."))  # repo root
sys.path.insert(0, HERE)
from qa.visual import compare, png  # noqa: E402  (E03)


def unpremultiply(r, g, b, a):
    # Same rounding as tools/oracle_cairo.py (kept in sync by hand, no cairo import here).
    if a == 0:
        return (0, 0, 0, 0)
    return (min(255, (r * 255 + a // 2) // a), min(255, (g * 255 + a // 2) // a),
            min(255, (b * 255 + a // 2) // a), a)


def load_raw(path):
    with open(path, "rb") as fh:
        head = fh.readline().split()
        w, h = int(head[0]), int(head[1])
        data = fh.read()
    if len(data) != w * h * 4:
        raise SystemExit(f"grade: {path}: short raster")
    img = png.Image(w, h)
    for i in range(w * h):
        img.px[i * 4:i * 4 + 4] = bytes(unpremultiply(*data[i * 4:i * 4 + 4]))
    return img


def main(argv):
    args = argv[1:]
    negative = None
    if "--negative" in args:
        k = args.index("--negative")
        negative = [s for s in args[k + 1].split(",") if s]
        del args[k:k + 2]
    if len(args) != 3:
        print(__doc__)
        return 2
    refdir, rawdir, outjson = args
    names = sorted(f[:-4] for f in os.listdir(refdir) if f.endswith(".png"))
    results, passed, failed = [], [], []
    for n in names:
        raw = os.path.join(rawdir, n + ".rgba")
        if not os.path.exists(raw):
            results.append({"scene": n, "status": "missing"})
            failed.append(n)
            continue
        actual = load_raw(raw)
        png.write(os.path.join(rawdir, n + ".png"), actual)
        expected = png.read(os.path.join(refdir, n + ".png"))
        v = compare.compare(expected, actual, None, os.path.join(rawdir, n + ".diff.png"))
        bg = [r for r in v["regions"] if r["name"] == "(background)"][0]
        results.append({"scene": n, "status": v["status"], "bad": bg["bad"], "aa": bg["aa"],
                        "max_delta": bg["max_delta"], "first_bad": bg["first_bad"],
                        "expected_sha256": v["expected_sha256"], "actual_sha256": v["actual_sha256"]})
        (passed if v["status"] == "pass" else failed).append(n)
    ref_manifest = os.path.join(refdir, "MANIFEST.json")
    out = {
        "v": 1,
        "tool": "frameworks/CoreGraphics/2d/tools/grade.py",
        "comparator": f"qa/visual/compare.py {compare.VERSION}",
        "tolerance": compare.load_spec(None)["defaults"],
        "reference_manifest_sha256": hashlib.sha256(open(ref_manifest, "rb").read()).hexdigest()
        if os.path.exists(ref_manifest) else None,
        "mode": "negative" if negative is not None else "positive",
        "scenes": len(names),
        "passed": len(passed),
        "failed": failed,
        "results": results,
    }
    if negative is not None:
        unknown = [n for n in negative if n not in names]
        caught = [n for n in negative if n in failed]
        missed = [n for n in negative if n in passed]
        out["negative_expected_to_fail"] = negative
        out["negative_caught"] = caught
        out["negative_missed"] = missed
        ok = not unknown and not missed and len(caught) == len(negative)
        out["status"] = "pass" if ok else "fail"
    else:
        out["status"] = "pass" if not failed and names else "fail"
    os.makedirs(os.path.dirname(os.path.abspath(outjson)), exist_ok=True)
    with open(outjson, "w") as fh:
        json.dump(out, fh, indent=1, sort_keys=True)
        fh.write("\n")
    if negative is not None:
        print(f"grade (negative control): {len(out['negative_caught'])}/{len(negative)} faulty scenes rejected"
              f" -> {out['status']}")
        if out["negative_missed"]:
            print("  NOT rejected: " + ", ".join(out["negative_missed"]))
    else:
        print(f"grade: {len(passed)}/{len(names)} scenes pass E03 -> {out['status']}")
        for r in results:
            if r["status"] != "pass":
                print(f"  FAIL {r['scene']}: bad={r.get('bad')} max_delta={r.get('max_delta')}"
                      f" first_bad={r.get('first_bad')}")
    return 0 if out["status"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
