"""Q01-1 check: build the library, render the frozen vectors, grade them
against the frozen Cairo masks, check analytic areas, and run the negative
controls (compile-time mutants that must fail their named vectors).
Original code, Apache-2.0. Standard-library Python 3.

usage: python3 -I tools/check.py [--out DIR] [--oracle] [--write-reference] [--record]
  --oracle           also rerun the Cairo oracle ($CAIRO_PYTHON, a separate
                     process) and compare it with the frozen reference
  --write-reference  re-freeze reference/cairo from the oracle (review the diff)
  --record           copy the verdicts into evidence/
"""
import argparse
import hashlib
import json
import os
import shlex
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
VEC = os.path.join(HERE, "vectors", "v0.json")
REF = os.path.join(HERE, "reference", "cairo")
CFLAGS = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-Wshadow", "-Wconversion",
          "-Wno-sign-conversion", "-I" + os.path.join(HERE, "include")]
SRC = ["path.c", "stroke.c", "raster.c"]
MUTANTS = {
    "swap_fill_rule": ("CGR_MUTANT_SWAP_FILL_RULE", "fill-rule"),
    "no_dash_rejoin": ("CGR_MUTANT_NO_DASH_REJOIN", "dash-rejoin"),
}
AREA_TOL = 0.005


def sha256(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def read_pgm(path):
    data = open(path, "rb").read()
    parts = data.split(b"\n", 3)
    assert parts[0] == b"P5" and parts[2] == b"255", path
    w, h = map(int, parts[1].split())
    px = parts[3]
    assert len(px) == w * h, path
    return w, h, px


def build(out, name, defines=(), main="run.c"):
    cc = shlex.split(os.environ.get("CC", "cc"))
    exe = os.path.join(out, name)
    cmd = cc + CFLAGS + ["-D" + d for d in defines] + [os.path.join(HERE, "src", s) for s in SRC] + \
        [os.path.join(HERE, "tests", main), "-lm", "-o", exe]
    subprocess.run(cmd, check=True)
    return exe


def fmt(v):
    return repr(float(v)) if isinstance(v, float) else str(v)


def script(spec, outdir):
    d = spec["defaults"]
    lines = []
    for v in spec["vectors"]:
        lines.append("V " + os.path.join(outdir, v["name"] + ".pgm"))
        lines.append("size %d %d" % tuple(v.get("size", d["size"])))
        lines.append("ctm " + " ".join(fmt(x) for x in v.get("ctm", d["ctm"])))
        lines.append("aa %d" % v.get("aa", d["aa"]))
        lines.append("op " + v["op"])
        s = v.get("stroke", {})
        if v["op"] == "stroke":
            lines.append("width " + fmt(s.get("width", 1)))
            lines.append("cap " + s.get("cap", "butt"))
            lines.append("join " + s.get("join", "miter"))
            lines.append("miter " + fmt(s.get("miter", 10)))
            if s.get("dash"):
                lines.append("dash %s %d %s" % (fmt(s.get("phase", 0)), len(s["dash"]),
                                                " ".join(fmt(x) for x in s["dash"])))
        for op in v["path"]:
            lines.append(" ".join([op[0]] + [fmt(x) for x in op[1:]]))
        lines.append("go")
    return "\n".join(lines) + "\n"


def render(exe, spec, outdir):
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([exe], input=script(spec, outdir).encode(), capture_output=True)
    if r.returncode:
        sys.stderr.write(r.stderr.decode())
        raise SystemExit("FAIL harness exited %d" % r.returncode)


def compare(a, b, tol):
    (w, h, pa), (w2, h2, pb) = a, b
    if (w, h) != (w2, h2):
        return {"pass": False, "why": "size"}
    diffs = [abs(x - y) for x, y in zip(pa, pb)]
    bad = sum(1 for x in diffs if x > tol["threshold"])
    mean = sum(diffs) / len(diffs)
    ok = bad <= tol["max_bad"] and mean <= tol["max_mean"]
    return {"pass": ok, "max": max(diffs), "mean": round(mean, 4), "bad": bad}


def grade(spec, refdir, gotdir):
    d = spec["defaults"]
    res = {}
    for v in spec["vectors"]:
        tol = dict(d["tolerance"], **v.get("tolerance", {}))
        res[v["name"]] = compare(read_pgm(os.path.join(refdir, v["name"] + ".pgm")),
                                 read_pgm(os.path.join(gotdir, v["name"] + ".pgm")), tol)
    return res


def areas(spec, gotdir):
    res = {}
    for v in spec["vectors"]:
        if "area" not in v:
            continue
        _, _, px = read_pgm(os.path.join(gotdir, v["name"] + ".pgm"))
        got = sum(px) / 255.0
        rel = abs(got - v["area"]) / v["area"]
        res[v["name"]] = {"pass": rel <= AREA_TOL, "expected": v["area"], "got": round(got, 4),
                          "rel_error": round(rel, 6)}
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build"))
    ap.add_argument("--oracle", action="store_true")
    ap.add_argument("--write-reference", action="store_true")
    ap.add_argument("--record", action="store_true")
    args = ap.parse_args()
    out = os.path.abspath(args.out)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    spec = json.load(open(VEC))
    names = [v["name"] for v in spec["vectors"]]
    assert len(set(names)) == len(names), "duplicate vector names"
    failed = []
    report = {"v": 0, "vectors_sha256": sha256(VEC)}

    if args.oracle or args.write_reference:
        py = shlex.split(os.environ.get("CAIRO_PYTHON", "python3"))
        odir = os.path.join(out, "oracle")
        r = subprocess.run(py + [os.path.join(HERE, "tools", "oracle_cairo.py"), VEC, odir],
                           capture_output=True, text=True)
        if r.returncode:
            sys.stderr.write(r.stderr)
            raise SystemExit("FAIL oracle")
        version = r.stdout.strip()
        print("== oracle:", version)
        if args.write_reference:
            os.makedirs(REF, exist_ok=True)
            for n in names:
                shutil.copy(os.path.join(odir, n + ".pgm"), os.path.join(REF, n + ".pgm"))
            manifest = {"v": 0, "oracle": version, "tolerance_px": 0.01,
                        "vectors_sha256": sha256(VEC),
                        "masks": {n: sha256(os.path.join(REF, n + ".pgm")) for n in names}}
            with open(os.path.join(REF, "MANIFEST.json"), "w") as f:
                json.dump(manifest, f, indent=1, sort_keys=True)
                f.write("\n")
            print("wrote", REF)
        else:
            # a different Cairo build may round differently: allow 2/255 per pixel
            same = grade(dict(spec, defaults=dict(spec["defaults"], tolerance={
                "threshold": 2, "max_bad": 0, "max_mean": 0.05})), REF, odir)
            bad = [n for n, r in same.items() if not r["pass"]]
            report["oracle_rerun"] = {"oracle": version, "mismatch": bad}
            print("== oracle rerun vs frozen reference:", "ok" if not bad else "MISMATCH " + ", ".join(bad))
            failed += ["oracle:" + n for n in bad]

    manifest = json.load(open(os.path.join(REF, "MANIFEST.json")))
    if manifest["vectors_sha256"] != sha256(VEC):
        raise SystemExit("FAIL vectors/v0.json changed since reference/cairo was frozen")
    for n in names:
        if sha256(os.path.join(REF, n + ".pgm")) != manifest["masks"][n]:
            raise SystemExit("FAIL reference/cairo/%s.pgm digest" % n)

    r = subprocess.run([build(out, "unit", main="unit.c")], capture_output=True, text=True)
    print(r.stdout, end="")
    report["unit"] = "pass" if r.returncode == 0 else "FAIL"
    if r.returncode:
        failed.append("unit")

    exe = build(out, "run")
    render(exe, spec, os.path.join(out, "lib"))
    g = grade(spec, REF, os.path.join(out, "lib"))
    a = areas(spec, os.path.join(out, "lib"))
    report["grade"] = g
    report["area"] = a
    print("== %d vectors vs frozen Cairo masks" % len(g))
    for n, r in g.items():
        print("  %-32s %s max %3d mean %.3f bad %d" % (n, "pass" if r["pass"] else "FAIL", r["max"], r["mean"], r["bad"]))
        if not r["pass"]:
            failed.append(n)
    print("== analytic area (%.1f%%)" % (AREA_TOL * 100))
    for n, r in a.items():
        print("  %-32s %s expected %.4f got %.4f rel %.6f" % (n, "pass" if r["pass"] else "FAIL",
                                                            r["expected"], r["got"], r["rel_error"]))
        if not r["pass"]:
            failed.append("area:" + n)

    report["negative"] = {}
    for mname, (define, tag) in MUTANTS.items():
        exe_m = build(out, "run_" + mname, [define])
        mdir = os.path.join(out, "mutant_" + mname)
        render(exe_m, spec, mdir)
        gm = grade(spec, REF, mdir)
        tagged = [v["name"] for v in spec["vectors"] if tag in v.get("tags", [])]
        caught = [n for n in tagged if not gm[n]["pass"]]
        missed = [n for n in tagged if gm[n]["pass"]]
        ok = bool(tagged) and not missed
        report["negative"][mname] = {"define": define, "tag": tag, "expected_fail": tagged,
                                     "failed": sorted(n for n, r in gm.items() if not r["pass"]),
                                     "missed": missed, "pass": ok}
        print("== negative %s (%s): %d/%d %s vectors fail%s" % (
            mname, define, len(caught), len(tagged), tag,
            "" if ok else "; MISSED " + ", ".join(missed)))
        for n in caught:
            print("  FAIL (expected) %-24s max %3d bad %d" % (n, gm[n]["max"], gm[n]["bad"]))
        if not ok:
            failed.append("negative:" + mname)

    report["failed"] = failed
    with open(os.path.join(out, "report.json"), "w") as f:
        json.dump(report, f, indent=1, sort_keys=True)
        f.write("\n")
    if args.record:
        os.makedirs(os.path.join(HERE, "evidence"), exist_ok=True)
        shutil.copy(os.path.join(out, "report.json"), os.path.join(HERE, "evidence", "report.json"))
    print("RESULT", "pass" if not failed else "FAIL " + ", ".join(failed))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
