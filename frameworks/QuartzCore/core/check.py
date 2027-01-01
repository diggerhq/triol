#!/usr/bin/env python3
"""M03 scene grading. Usage: check.py --clean DIR --negative DIR --out DIR

DIR holds what tests/scene.rs wrote with M03_OUT (frames.json, one PPM per capture).
The independent oracle (oracle/oracle.py) renders the expected captures and the
expected frame list. Two checks per run:

  frames  : the ticks that presented a frame equal the oracle's, and the render
            server rejected no commit;
  pixels  : every named capture passes qa/visual/compare.py (E03) against the
            oracle with vectors/regions-v0.json.

The clean run must pass both. The negative run (feature double-commit: each
transaction is committed a second time one run-loop turn later) must fail the
frames check through the frame list (extra or missing ticks), not only
through a rejected commit. Exit 0 only when both hold.
"""
import argparse
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(HERE, "oracle"))
from qa.visual import compare, png  # noqa: E402
import oracle  # noqa: E402

SCENE = os.path.join(HERE, "vectors", "scene-v0.json")
REGIONS = os.path.join(HERE, "vectors", "regions-v0.json")


def ppm_to_png(src, dst):
    data = open(src, "rb").read()
    magic, dims, maxv, px = data.split(b"\n", 3)
    assert magic == b"P6" and maxv == b"255", src
    w, h = map(int, dims.split())
    img = png.Image(w, h)
    for i in range(w * h):
        img.set(i % w, i // w, (px[3 * i], px[3 * i + 1], px[3 * i + 2], 255))
    png.write(dst, img)


def grade(run, expected_dir, spec, out):
    os.makedirs(out, exist_ok=True)
    frames = json.load(open(os.path.join(run, "frames.json")))
    exp = json.load(open(os.path.join(expected_dir, "frames.json")))
    extra = sorted(set(frames["presented_ticks"]) - set(exp["presented_ticks"]))
    missing = sorted(set(exp["presented_ticks"]) - set(frames["presented_ticks"]))
    fr = {
        "status": "pass" if not extra and not missing and not frames["apply_errors"] else "fail",
        "expected_frames": exp["frames_presented"],
        "actual_frames": frames["frames_presented"],
        "extra_ticks": extra,
        "missing_ticks": missing,
        "apply_errors": frames["apply_errors"],
    }
    caps = {}
    for c in json.load(open(SCENE))["captures"]:
        name = c["name"]
        act = os.path.join(out, name + ".png")
        ppm_to_png(os.path.join(run, name + ".ppm"), act)
        v = compare.compare(png.read(os.path.join(expected_dir, name + ".png")), png.read(act), spec,
                            diff_path=os.path.join(out, name + ".diff.png"))
        caps[name] = {"status": "pass" if not v["failed"] else "fail", "summary": compare.summary(v),
                      "max_delta": max(r["max_delta"] for r in v["regions"])}
    px = "pass" if all(c["status"] == "pass" for c in caps.values()) else "fail"
    return {"frames": fr, "pixels": {"status": px, "captures": caps},
            "completed": frames["completed"], "unsupported": frames["unsupported"]}


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--clean", required=True)
    ap.add_argument("--negative", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    exp = os.path.join(a.out, "expected")
    oracle.main(["oracle", SCENE, exp])
    spec = json.load(open(REGIONS))
    clean = grade(a.clean, exp, spec, os.path.join(a.out, "clean"))
    neg = grade(a.negative, exp, spec, os.path.join(a.out, "negative"))
    ok_clean = clean["frames"]["status"] == "pass" and clean["pixels"]["status"] == "pass"
    # The fault must show in the frame list itself, not only as a rejected commit.
    ok_neg = bool(neg["frames"]["extra_ticks"] or neg["frames"]["missing_ticks"])
    verdict = {"v": 0, "ticket": "M03", "scene": "scene-v0", "clean": clean, "negative_double_commit": neg,
               "result": "pass" if ok_clean and ok_neg else "fail",
               "scope": "host proxy: stub CoreGraphics and stub X01 surface, graded against an "
                        "independent Python oracle; not a Mac capture and not a guest run"}
    json.dump(verdict, open(os.path.join(a.out, "verdict.json"), "w"), indent=1)
    f = clean["frames"]
    print(f"clean frames: {f['status']} ({f['actual_frames']} presented, oracle {f['expected_frames']})")
    for n, c in clean["pixels"]["captures"].items():
        print(f"clean {n}: {c['summary']} (max delta {c['max_delta']})")
    f = neg["frames"]
    print(f"negative frames: {f['status']} ({f['actual_frames']} presented, oracle {f['expected_frames']}, "
          f"extra ticks {f['extra_ticks']}, missing {f['missing_ticks']}, apply errors {len(f['apply_errors'])})")
    print(f"negative pixels: {neg['pixels']['status']}")
    print("SCENE " + verdict["result"].upper())
    return 0 if verdict["result"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
