"""Perceptual image comparator with named regions and anti-aliasing/font masks.

    python3 -m qa.visual.compare EXPECTED.png ACTUAL.png [--regions SPEC.json]
                                 [--out VERDICT.json] [--diff DIFF.png]

Exit 0 pass, 1 fail, 2 usage or input error. See README.md for the rule and
the documented tolerance.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys

from . import png
from .color import dist, lab_image

TOOL = "tirol-visual-compare"
VERSION = 0

# The documented tolerance (README.md, "Tolerance"). Distances are Oklab x 100,
# so black vs white is 100 and 1 is about one just-noticeable step.
DEFAULTS = {
    "delta": 2.0,      # any pixel may differ by this much
    "edge_min": 10.0,  # a pixel is on an edge when its 3x3 neighbourhood spans this much
    "aa_ratio": 0.35,  # an edge pixel may differ by delta + aa_ratio * local contrast
    "max_bad": 0,      # pixels beyond tolerance allowed per region
}
KINDS = {
    "default": {},
    "strict": {"aa_ratio": 0.0},                  # exact up to delta: icons, solid UI
    "text": {"aa_ratio": 0.45},                   # font mask: glyph-edge rendering differs more
    "ignore": {},                                 # never compared (clock, cursor, caret)
}
KEYS = set(DEFAULTS) | {"name", "rect", "kind"}

def _load(path):
    with open(path) as f:
        return json.load(f)



class SpecError(ValueError):
    pass


def load_spec(obj) -> dict:
    if obj is None:
        obj = {"v": 0, "regions": []}
    if obj.get("v") != VERSION:
        raise SpecError("spec v must be 0")
    defaults = dict(DEFAULTS)
    for k, v in obj.get("defaults", {}).items():
        if k not in DEFAULTS:
            raise SpecError(f"unknown default {k!r}")
        defaults[k] = v
    regions, names = [], set()
    for r in obj.get("regions", []):
        extra = set(r) - KEYS
        if extra:
            raise SpecError(f"region {r.get('name')!r}: unknown keys {sorted(extra)}")
        name, kind = r.get("name"), r.get("kind", "default")
        if not isinstance(name, str) or not name or name in names:
            raise SpecError(f"region name missing or duplicate: {name!r}")
        if kind not in KINDS:
            raise SpecError(f"region {name!r}: unknown kind {kind!r}")
        rect = r.get("rect")
        if not (isinstance(rect, list) and len(rect) == 4 and all(isinstance(v, int) for v in rect)
                and rect[2] > 0 and rect[3] > 0):
            raise SpecError(f"region {name!r}: rect must be [x, y, w, h] integers")
        names.add(name)
        p = dict(defaults)
        p.update(KINDS[kind])
        p.update({k: r[k] for k in DEFAULTS if k in r})
        regions.append({"name": name, "kind": kind, "rect": rect, "p": p})
    return {"defaults": defaults, "regions": regions}


def _sha(img: png.Image) -> str:
    return hashlib.sha256(bytes((img.w & 0xFFFF).to_bytes(2, "big") + (img.h & 0xFFFF).to_bytes(2, "big")) + bytes(img.px)).hexdigest()


def _contrast(lab, w, h):
    """Largest distance between each pixel and its 8 neighbours."""
    out = [0.0] * (w * h)
    for y in range(h):
        for x in range(w):
            c, m = lab[y * w + x], 0.0
            for dy in (-1, 0, 1):
                yy = y + dy
                if 0 <= yy < h:
                    for dx in (-1, 0, 1):
                        xx = x + dx
                        if 0 <= xx < w and (dx or dy):
                            d = dist(c, lab[yy * w + xx])
                            if d > m:
                                m = d
            out[y * w + x] = m
    return out


def _owner_map(spec, w, h):
    owner = [-1] * (w * h)
    for idx, r in enumerate(spec["regions"]):
        x, y, rw, rh = r["rect"]
        for yy in range(max(0, y), min(h, y + rh)):
            for xx in range(max(0, x), min(w, x + rw)):
                owner[yy * w + xx] = idx
    return owner


def _judge_pixel(d, ce, ca, p):
    """0 same, 1 anti-aliasing difference within tolerance, 2 bad."""
    if d <= p["delta"]:
        return 0
    c = max(ce, ca)
    if p["aa_ratio"] > 0 and c >= p["edge_min"] and d <= p["delta"] + p["aa_ratio"] * c:
        return 1
    return 2


def _shift_hint(le, la, w, h, rect, p, ce, ca):
    """Return (dx, dy) if moving the actual region by it makes it match."""
    x, y, rw, rh = rect
    x0, y0, x1, y1 = max(0, x), max(0, y), min(w, x + rw), min(h, y + rh)
    best = None
    for dy in range(-2, 3):
        for dx in range(-2, 3):
            if not (dx or dy):
                continue
            bad = 0
            for yy in range(y0, y1):
                sy = yy + dy
                for xx in range(x0, x1):
                    sx = xx + dx
                    if not (0 <= sx < w and 0 <= sy < h):
                        continue
                    i, j = yy * w + xx, sy * w + sx
                    if _judge_pixel(dist(le[i], la[j]), ce[i], ca[j], p) == 2:
                        bad += 1
                        if bad > p["max_bad"]:
                            break
                if bad > p["max_bad"]:
                    break
            if bad <= p["max_bad"]:
                cand = (abs(dx) + abs(dy), dx, dy)
                if best is None or cand < best:
                    best = cand
    return None if best is None else [best[1], best[2]]


def compare(expected: png.Image, actual: png.Image, spec_obj=None, diff_path: str | None = None) -> dict:
    spec = load_spec(spec_obj)
    verdict = {"v": VERSION, "tool": TOOL, "expected_sha256": _sha(expected), "actual_sha256": _sha(actual),
               "size": [expected.w, expected.h], "defaults": spec["defaults"]}
    if (expected.w, expected.h) != (actual.w, actual.h):
        verdict.update(status="fail", reason="size_mismatch", actual_size=[actual.w, actual.h],
                       failed=["(image)"], regions=[])
        return verdict
    w, h = expected.w, expected.h
    le, la = lab_image(expected.px, w * h), lab_image(actual.px, w * h)
    ce, ca = _contrast(le, w, h), _contrast(la, w, h)
    owner = _owner_map(spec, w, h)
    bg = {"name": "(background)", "kind": "default", "rect": [0, 0, w, h], "p": spec["defaults"]}
    regs = spec["regions"] + [bg]
    stats = [{"name": r["name"], "kind": r["kind"], "rect": r["rect"], "pixels": 0, "aa": 0, "bad": 0,
              "max_delta": 0.0, "first_bad": None} for r in regs]
    marks = bytearray(w * h)
    for i in range(w * h):
        k = owner[i]
        r = regs[k]
        s = stats[k]
        s["pixels"] += 1
        if r["kind"] == "ignore":
            continue
        d = dist(le[i], la[i])
        m = _judge_pixel(d, ce[i], ca[i], r["p"])
        marks[i] = m
        if d > s["max_delta"]:
            s["max_delta"] = d
        if m == 1:
            s["aa"] += 1
        elif m == 2:
            s["bad"] += 1
            if s["first_bad"] is None:
                s["first_bad"] = [i % w, i // w]
    failed = []
    for r, s in zip(regs, stats):
        s["max_delta"] = round(s["max_delta"], 2)
        if r["kind"] == "ignore":
            s["status"] = "ignored"
        elif s["bad"] > r["p"]["max_bad"]:
            s["status"] = "fail"
            failed.append(r["name"])
            if r is not bg:
                hint = _shift_hint(le, la, w, h, r["rect"], r["p"], ce, ca)
                if hint:
                    s["hint"] = {"shifted_by": hint}
        else:
            s["status"] = "pass"
    verdict.update(status="fail" if failed else "pass", failed=failed,
                   regions=[s for s in stats if s["pixels"]])
    if diff_path:
        out = png.Image(w, h)
        for i in range(w * h):
            g = 255 - (255 - int(le[i][0] * 2.55 if le[i][0] > 0 else 0)) // 4
            col = {0: (g, g, g), 1: (255, 200, 0), 2: (230, 0, 0)}[marks[i]]
            out.px[i * 4:i * 4 + 4] = bytes(col) + b"\xff"
        png.write(diff_path, out)
    return verdict


def summary(verdict: dict) -> str:
    if verdict["status"] == "pass":
        return "PASS"
    if verdict.get("reason") == "size_mismatch":
        return f"FAIL size {verdict['size']} != {verdict['actual_size']}"
    parts = []
    for s in verdict["regions"]:
        if s["status"] == "fail":
            t = f"{s['name']} ({s['bad']} px, max delta {s['max_delta']}, first at {s['first_bad']}"
            if "hint" in s:
                t += f", shifted by {s['hint']['shifted_by']}"
            parts.append(t + ")")
    return "FAIL " + "; ".join(parts)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python3 -m qa.visual.compare")
    ap.add_argument("expected")
    ap.add_argument("actual")
    ap.add_argument("--regions")
    ap.add_argument("--out")
    ap.add_argument("--diff")
    a = ap.parse_args(argv)
    try:
        spec = _load(a.regions) if a.regions else None
        v = compare(png.read(a.expected), png.read(a.actual), spec, a.diff)
    except (OSError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    if a.out:
        with open(a.out, "w") as f:
            json.dump(v, f, indent=1, sort_keys=True)
            f.write("\n")
    print(summary(v))
    return 0 if v["status"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
