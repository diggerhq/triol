#!/usr/bin/env python3
"""Compile every libs-base and libs-gui translation unit for arm64-apple-macosx11
with the generated headers, one clang -c per file, the way N01 measured them.

Usage: compile.py SRC WORK OUT RESULTS [jobs]
  SRC      fetch.sh directory      WORK  scratch
  OUT      gen.py output (GNUstepBase/, GNUstepGUI/, cflags.json)
  RESULTS  receives build-files.tsv and summary.json

An object counts only if clang exits 0 and the file is a thin arm64 MH_OBJECT.
Scratch paths are replaced by $SRC/$WORK/$OUT so the results compare across runs.
Set GSC_ONLY to a regex on the repo-relative path to compile a subset (debugging;
the summary then says so and check.py refuses it).
"""
import concurrent.futures as cf, hashlib, json, os, re, struct, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import env

EXT = {".m": "objective-c", ".mm": "objective-c++", ".c": "c", ".cc": "c++", ".cpp": "c++"}
SKIP = {".git", "Tests", "tests", "test", "Examples", "examples", "Tools", "tools"}
NM = os.environ.get("NM", "llvm-nm")
# The four TUs the ticket names as positive evidence.
REQUIRED = ["libs-base/Source/NSObject.m", "libs-base/Source/NSString.m",
            "libs-base/Source/NSArray.m", "libs-base/Source/NSDictionary.m"]
# N01's candidates (worker/N01 afc9315, cand-gnustep.json): headers, includes, defines.
CANDS = [
    {"id": "gnustep-base", "repo": "libs-base", "config": "GNUstepBase",
     "frameworks": {"Foundation": "Headers/Foundation", "GNUstepBase": "Headers/GNUstepBase"},
     "includes": ["Headers", "Source", "Source/Additions"],
     "defines": ["GNUSTEP", "GNUSTEP_BASE_INTERNAL=1", "GNUSTEP_RUNTIME=0"]},
    {"id": "gnustep-gui", "repo": "libs-gui", "config": "GNUstepGUI", "with": "gnustep-base",
     "frameworks": {"AppKit": "Headers/AppKit", "GNUstepGUI": "Headers/Additions/GNUstepGUI"},
     "includes": ["Headers", "Headers/Additions", "Source"],
     "defines": ["GNUSTEP", "GNUSTEP_GUI_INTERNAL=1"]},
]
BASELINE = {"gnustep-base": [3, 280], "gnustep-gui": [0, 329],
            "source": "N01 results/ranking (worker/N01 afc9315, PR #231): no generated config headers"}


def link_headers(src, work, cand):
    top = os.path.join(work, "hdr", cand["id"])
    for fw, sub in cand["frameworks"].items():
        d = os.path.join(top, fw)
        os.makedirs(d, exist_ok=True)
        for dp, dn, fn in os.walk(os.path.join(src, cand["repo"], sub)):
            dn[:] = sorted(x for x in dn if x not in SKIP)
            for n in sorted(fn):
                t = os.path.join(d, n)
                if n.endswith(".h") and not os.path.lexists(t):
                    os.symlink(os.path.join(dp, n), t)
    return top


def sources(src, repo):
    for dp, dn, fn in os.walk(os.path.join(src, repo, "Source")):
        dn[:] = sorted(x for x in dn if x not in SKIP)
        for n in sorted(fn):
            if os.path.splitext(n)[1] in EXT:
                yield os.path.join(dp, n)


def run(job):
    try:
        r = subprocess.run(job["cmd"], capture_output=True, text=True, timeout=300)
        ok, err = r.returncode == 0 and os.path.exists(job["obj"]), r.stderr
    except subprocess.TimeoutExpired:
        ok, err = False, "error: timeout after 300 s"
    syms = 0
    if ok:
        with open(job["obj"], "rb") as f:
            if struct.unpack("<4I", f.read(16)) != (0xfeedfacf, 0x0100000c, 0, 1):
                raise SystemExit("not a thin arm64 MH_OBJECT: " + job["rel"])
        nm = subprocess.run([NM, "-g", "--defined-only", "-j", job["obj"]], check=True, capture_output=True, text=True)
        syms = len(set(nm.stdout.split()))
    first = "" if ok else next((l for l in err.splitlines() if "error:" in l), "error: (no message)")
    return ok, syms, first


def main():
    src, work, out, results = [os.path.abspath(x) for x in sys.argv[1:5]]
    jobs_n = int(sys.argv[5]) if len(sys.argv) > 5 else os.cpu_count()
    only = os.environ.get("GSC_ONLY")
    flags, objinc = env.base_flags(src, work)
    cflags = json.load(open(os.path.join(out, "cflags.json")))
    byid = {c["id"]: c for c in CANDS}
    jobs = []
    for c in CANDS:
        chain = [c] + ([byid[c["with"]]] if c.get("with") else [])
        incs = ["-I", out, "-I", os.path.join(out, c["config"])]
        incs += [x for k in chain for x in ("-I", link_headers(src, work, k))]
        incs += [x for k in chain for d in k["includes"] for x in ("-I", os.path.join(src, k["repo"], d))]
        defs = ["-D" + d for d in c["defines"]] + cflags
        for p in sources(src, c["repo"]):
            rel = os.path.relpath(p, src)
            if only and not re.search(only, rel):
                continue
            obj = os.path.join(work, "obj", hashlib.sha256(rel.encode()).hexdigest()[:16] + ".o")
            if os.path.exists(obj):
                os.unlink(obj)
            cmd = [env.CC] + objinc + incs + defs + flags + ["-O0", "-w", "-ferror-limit=3",
                                                          "-x", EXT[os.path.splitext(p)[1]], "-c", p, "-o", obj]
            jobs.append({"cand": c["id"], "rel": rel, "cmd": cmd, "obj": obj})
    os.makedirs(os.path.join(work, "obj"), exist_ok=True)
    with cf.ThreadPoolExecutor(jobs_n) as ex:
        got = list(ex.map(run, jobs))

    def norm(s):
        for path, tag in ((out, "$OUT"), (work, "$WORK"), (src, "$SRC")):
            s = s.replace(path, tag)
        return re.sub(r"\s+", " ", s).strip()[:240]

    rows, counts = [], {}
    for j, (ok, syms, first) in sorted(zip(jobs, got), key=lambda x: x[0]["rel"]):
        counts.setdefault(j["cand"], [0, 0])
        counts[j["cand"]][0] += ok
        counts[j["cand"]][1] += 1
        rows.append("\t".join([j["cand"], j["rel"], "ok" if ok else "fail", str(syms), norm(first)]))
    os.makedirs(results, exist_ok=True)
    with open(os.path.join(results, "build-files.tsv"), "w") as f:
        f.write("# candidate\tfile\tresult\tglobal_symbols\tfirst_error\n")
        f.write("\n".join(rows) + "\n")
    st = {r.split("\t")[1]: r.split("\t")[2] for r in rows}
    summary = {"v": 0, "clang": env.clang_version(), "target": env.TARGET, "subset": only or None,
               "cflags": cflags, "counts": {k: {"ok": v[0], "total": v[1]} for k, v in sorted(counts.items())},
               "required": {t: st.get(t, "missing") for t in REQUIRED},
               "baseline": BASELINE}
    with open(os.path.join(results, "summary.json"), "w") as f:
        json.dump(summary, f, indent=1, sort_keys=True)
        f.write("\n")
    for k, v in sorted(counts.items()):
        print("%s %d / %d" % (k, v[0], v[1]))
    print("required:", ", ".join("%s %s" % (os.path.basename(t), s) for t, s in summary["required"].items()))


if __name__ == "__main__":
    main()
