#!/usr/bin/env python3
"""Tirol ImageIO (Q04) grader: run the probe over the frozen fixtures and grade every
result against vectors/v0.json. Prints one line per check (PASS/FAIL) and a JSON
summary; exit 0 only if every check passes.

Usage: grade.py PROBE FIXTURES OUTDIR [--vector vectors/v0.json] [--json RESULT]
       grade.py --freeze FIXTURES      (rewrite only the fixture sha256 table)

Pixel references never come from the probe: they come from gen.py (the model that
wrote the fixture) or from the generating pattern for lossy formats."""
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen  # noqa: E402

VECTOR = os.path.join(HERE, "..", "vectors", "v0.json")
_gen_cache = {}


def gen_expect(name, i):
    if not _gen_cache:
        _gen_cache.update(gen.build()[1])
    return _gen_cache[name][i]


def pattern(w, h, alpha, shift):
    out = bytearray()
    for y in range(h):
        for x in range(w):
            out += bytes((((x * 255 // max(w - 1, 1)) + shift) & 255, y * 255 // max(h - 1, 1),
                          ((x ^ y) * 16) & 255,
                          255 - (x + y) * 255 // max(w + h - 2, 1) if alpha else 255))
    return bytes(out)


def orient(px, w, h, o):
    """Apply EXIF orientation o to RGBA px (stored order) -> (px, w, h) as displayed."""
    def at(x, y):
        return px[(y * w + x) * 4:(y * w + x) * 4 + 4]
    ow, oh = (h, w) if o >= 5 else (w, h)
    out = bytearray()
    for Y in range(oh):
        for X in range(ow):
            x, y = {1: (X, Y), 2: (w - 1 - X, Y), 3: (w - 1 - X, h - 1 - Y), 4: (X, h - 1 - Y),
                    5: (Y, X), 6: (Y, h - 1 - X), 7: (w - 1 - Y, h - 1 - X), 8: (w - 1 - Y, X)}[o]
            out += at(x, y)
    return bytes(out), ow, oh


def reference(ref, fname, i):
    if ref == "gen":
        return gen_expect(fname, i)
    kind = ref[0]
    if kind == "pattern":
        return pattern(*ref[1:])
    if kind == "gray":
        return gen.gray_to_rgba(gen.gray_pattern(ref[1], ref[2]))
    if kind == "gen":
        return gen_expect(ref[1], ref[2])
    if kind == "orientp":
        return orient(pattern(*ref[1]), ref[1][0], ref[1][1], ref[2])[0]
    if kind == "orient":
        e = gen_expect(ref[1], ref[2])
        probe_w = {"png_exif_orient6.png": 16, "tiff_pages.tif": 10}[ref[1]]
        return orient(e, probe_w, len(e) // 4 // probe_w, ref[3])[0]
    raise ValueError(ref)


def compare(got, want, cmp, lossy):
    """-> (ok, detail)."""
    if want is None:
        return False, "no reference"
    if len(got) != len(want):
        return False, "size %d != %d" % (len(got), len(want))
    if cmp == "exact":
        bad = sum(1 for a, b in zip(got, want) if a != b)
        return bad == 0, "%d bytes differ" % bad
    if cmp == "exact_a0":  # RGB under alpha 0 is not preserved by the encoder (WebP lossless, exact=0)
        bad = sum(1 for k in range(0, len(got), 4)
                  if got[k + 3] != want[k + 3] or (want[k + 3] and got[k:k + 3] != want[k:k + 3]))
        return bad == 0, "%d pixels differ" % bad
    if cmp == "premul1":
        worst = 0
        for k in range(0, len(got), 4):
            ga, wa = got[k + 3], want[k + 3]
            worst = max(worst, abs(ga - wa))
            for c in range(3):
                worst = max(worst, abs(got[k + c] * ga // 255 - want[k + c] * wa // 255))
        return worst <= 1, "max premultiplied diff %d" % worst
    if cmp in ("lossy", "lossy2"):
        scale = 2 if cmp == "lossy2" else 1  # lossy2: re-encoding an already lossy image
        diffs = [abs(a - b) for a, b in zip(got, want)]
        mae = sum(diffs) / len(diffs)
        mx = max(diffs)
        return mae <= lossy["mae"] * scale and mx <= lossy["max"] * scale, "mae %.2f max %d" % (mae, mx)
    raise ValueError(cmp)


def subset(want, got, path=""):
    """Every key in want must be in got with an equal value. -> list of mismatches."""
    bad = []
    if isinstance(want, dict):
        if not isinstance(got, dict):
            return ["%s: want dict, got %r" % (path or "props", got)]
        for k, v in want.items():
            if k not in got:
                bad.append("%s%s missing" % (path, k))
            else:
                bad += subset(v, got[k], path + k + ".")
        return bad
    if isinstance(want, float) or isinstance(got, float):
        ok = isinstance(got, (int, float)) and not isinstance(got, bool) and abs(got - want) < 1e-4
    else:
        ok = type(want) is type(got) and want == got
    return [] if ok else ["%s = %r, want %r" % (path.rstrip("."), got, want)]


class Grader:
    def __init__(self, probe, fixtures, outdir, vector):
        self.probe, self.fx, self.out, self.v = probe, fixtures, outdir, vector
        self.results = []

    def check(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": detail})
        print("%s %s%s" % ("PASS" if ok else "FAIL", name, "" if ok else "  -- " + detail), flush=True)

    def run(self, *args):
        p = subprocess.run([self.probe, self.out] + list(args), capture_output=True, text=True, timeout=120)
        lines = [json.loads(l) for l in p.stdout.splitlines() if l.startswith("{")]
        ok = p.returncode == 0 and lines and lines[-1].get("mode") == "leaks"
        return ok, lines, p

    def probe_ran(self, tag, ok, lines, p):
        if not ok:
            self.check(tag + ".ran", False, "rc=%d stderr=%s" % (p.returncode, p.stderr[-400:]))
            return False
        self.check(tag + ".leaks", lines[-1]["objects"] == 0, "%d CF objects leaked" % lines[-1]["objects"])
        return True

    def rgba(self, img):
        with open(os.path.join(self.out, img["rgba"]), "rb") as f:
            return f.read()

    def image(self, tag, got, want, fname, i):
        if want.get("image", 1) is None:
            self.check(tag + ".no_image", got is None, "got a %rx%r image" % (got and got["w"], got and got["h"]))
            return
        if got is None:
            self.check(tag + ".image", False, "no image")
            return
        for k in ("w", "h", "alpha_info", "model"):
            self.check("%s.%s" % (tag, k), got[k] == want[k], "%r != %r" % (got[k], want[k]))
        if got["w"] == want["w"] and got["h"] == want["h"]:
            ok, d = compare(self.rgba(got), reference(want["ref"], fname, i), want["cmp"], self.v["lossy"])
            self.check(tag + ".pixels", ok, d)

    def files(self):
        for fname, want in sorted(self.v["files"].items()):
            tag = "read." + fname
            ok, lines, p = self.run("read", os.path.join(self.fx, fname))
            if not self.probe_ran(tag, ok, lines, p):
                continue
            got = lines[0]
            self.check(tag + ".type", got.get("type") == want["type"], "%r" % got.get("type"))
            self.check(tag + ".status", got.get("status") == want["status"], "%r" % got.get("status"))
            self.check(tag + ".count", got.get("count") == want["count"], "%r" % got.get("count"))
            if "props" in want:
                bad = subset(want["props"], got.get("props"))
                self.check(tag + ".props", not bad, "; ".join(bad))
            self.check(tag + ".t0", got.get("t0", []) == want.get("t0", []), "%r" % got.get("t0"))
            imgs = got.get("images", [])
            for i, wi in enumerate(want["images"]):
                it = "%s[%d]" % (tag, i)
                gi = imgs[i] if i < len(imgs) else {"status": None, "props": None, "image": None}
                self.check(it + ".status", gi["status"] == wi["status"], "%r" % gi["status"])
                if "props" in wi:
                    bad = subset(wi["props"], gi["props"])
                    self.check(it + ".props", not bad, "; ".join(bad))
                self.image(it, gi["image"], wi, fname, i)
            # One past the last image: never an image.
            past = imgs[want["count"]] if len(imgs) > want["count"] else {"image": None}
            self.check(tag + ".past_end_no_image", past["image"] is None, "image past the end")

    def incremental(self):
        for c in self.v["incremental"]:
            tag = "incremental.%s.step%d" % (c["file"], c["step"])
            ok, lines, p = self.run("incremental", str(c["step"]), os.path.join(self.fx, c["file"]))
            if not self.probe_ran(tag, ok, lines, p):
                continue
            steps = lines[0]["steps"]
            n = steps[-1][0]
            # Before the last byte the file is not complete and image 0 only appears once its data is all there;
            # at the end: Complete and an image.
            early_complete = [s for s in steps[:-1] if s[1] == 0]
            self.check(tag + ".not_complete_early", not early_complete, "Complete at %r" % early_complete[:1])
            bad_status = [s for s in steps[:-1] if s[1] not in (-2, -1, 0)]
            self.check(tag + ".partial_status", not bad_status, "status %r" % bad_status[:1])
            self.check(tag + ".final", steps[-1][0] == n and steps[-1][1] == 0 and steps[-1][3] == 1 and lines[0]["final"] == 0,
                       "last step %r final %r" % (steps[-1], lines[0]["final"]))
            counts = [s[2] for s in steps]
            self.check(tag + ".count_monotonic", counts == sorted(counts), "%r" % counts)

    def thumbs(self):
        for c in self.v["thumbs"]:
            tag = "thumb.%s.max%d%s" % (c["file"], c["max"], ".t" if c["transform"] else "")
            ok, lines, p = self.run("thumb", str(c["max"]), "1" if c["transform"] else "0", os.path.join(self.fx, c["file"]))
            if not self.probe_ran(tag, ok, lines, p):
                continue
            got = lines[0]
            img = got["image"]
            self.check(tag + ".size", img is not None and (img["w"], img["h"]) == (c["w"], c["h"]),
                       repr(img and (img["w"], img["h"])))
            if img and "ref" in c and (img["w"], img["h"]) == (c["w"], c["h"]):
                okp, d = compare(self.rgba(img), reference(c["ref"], None, 0), "exact", None)
                self.check(tag + ".pixels", okp, d)
            self.check(tag + ".no_embedded_thumbnail", got["no_options"] is False, "thumbnail without FromImage options")
            self.check(tag + ".t0", got["t0"] == c.get("t0", []), "%r" % got["t0"])

    def writes(self):
        for k, c in enumerate(self.v["writes"]):
            ext = c["uti"].split(".")[-1]
            out = os.path.join(self.out, "w%02d_%s.%s" % (k, c["in"].replace(".", "_"), ext))
            tag = "write.%s.%s" % (c["in"], c["uti"])
            ok, lines, p = self.run("write", c["uti"], str(c.get("quality", -1)), str(c.get("orient", 0)),
                                    os.path.join(self.fx, c["in"]), out)
            if not self.probe_ran(tag, ok, lines, p):
                continue
            w = lines[0]
            self.check(tag + ".t0", w["t0"] == c.get("t0", []), "%r" % w["t0"])
            if c.get("ok", True) is False:
                self.check(tag + ".refused", not w["ok"] and not os.path.exists(out), "ok=%r" % w["ok"])
                continue
            self.check(tag + ".ok", w["ok"], "Finalize failed")
            if not w["ok"]:
                continue
            ok1, a, p1 = self.run("read", os.path.join(self.fx, c["in"]))
            ok2, b, p2 = self.run("read", out)
            if not (ok1 and ok2):
                self.check(tag + ".reread", False, p2.stderr[-300:])
                continue
            src, dst = a[0], b[0]
            self.check(tag + ".type", dst["type"] == c["uti"], "%r" % dst["type"])
            self.check(tag + ".count", dst["count"] == c.get("count", 1), "%r" % dst["count"])
            if dst["images"] and dst["images"][0]["props"] is not None:
                bad = subset(c["props"], dst["images"][0]["props"])
                self.check(tag + ".props", not bad, "; ".join(bad))
            for i in range(min(src["count"], dst["count"])):
                si, di = src["images"][i]["image"], dst["images"][i]["image"]
                if not (si and di):
                    self.check("%s[%d].image" % (tag, i), False, "missing image")
                    continue
                if (si["w"], si["h"]) != (di["w"], di["h"]):
                    self.check("%s[%d].size" % (tag, i), False, "%r" % ((di["w"], di["h"]),))
                    continue
                okp, d = compare(self.rgba(di), self.rgba(si), c["cmp"], self.v["lossy"])
                self.check("%s[%d].pixels" % (tag, i), okp, d)

    def mismatch(self):
        for c in self.v["count_mismatch"]:
            tag = "count_mismatch.%s" % c["uti"]
            ok, lines, p = self.run("count-mismatch", c["uti"], os.path.join(self.fx, c["in"]))
            if self.probe_ran(tag, ok, lines, p):
                self.check(tag + ".refused", lines[0]["ok"] is c["ok"] and lines[0]["bytes"] == 0, "%r" % lines[0])

    def hashes(self):
        for fname, h in sorted(self.v["sha256"].items()):
            path = os.path.join(self.fx, fname)
            got = hashlib.sha256(open(path, "rb").read()).hexdigest() if os.path.exists(path) else None
            self.check("fixture." + fname, got == h, "sha256 %s != frozen %s" % (got, h))


def main():
    a = sys.argv[1:]
    vpath = VECTOR
    if "--vector" in a:
        i = a.index("--vector"); vpath = a[i + 1]; del a[i:i + 2]
    jout = None
    if "--json" in a:
        i = a.index("--json"); jout = a[i + 1]; del a[i:i + 2]
    vector = json.load(open(vpath))
    if a and a[0] == "--freeze":
        fx = a[1]
        vector["sha256"] = {n: hashlib.sha256(open(os.path.join(fx, n), "rb").read()).hexdigest() for n in sorted(vector["files"])}
        json.dump(vector, open(vpath, "w"), indent=1, sort_keys=True)
        print("froze %d fixture hashes" % len(vector["sha256"]))
        return 0
    if len(a) != 3:
        print(__doc__)
        return 2
    os.makedirs(a[2], exist_ok=True)
    g = Grader(a[0], a[1], a[2], vector)
    g.hashes()
    g.files()
    g.incremental()
    g.thumbs()
    g.writes()
    g.mismatch()
    fails = [r for r in g.results if not r["ok"]]
    summary = {"vector": vector["vector"], "checks": len(g.results), "passed": len(g.results) - len(fails),
               "failed": len(fails), "reference": "construction (not Mac)"}
    print(json.dumps(summary))
    if jout:
        json.dump({"summary": summary, "results": g.results}, open(jout, "w"), indent=1)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
