#!/usr/bin/env python3
"""I04 evaluator: the decision's inputs must reproduce from I02's and I03's own scripts.

Original code (Apache-2.0). Standard library only (measure.py needs llvm-nm, ninja).

  verify.py i02 I02_OUT     re-measure the I02 artifact (research/darling-userland/run.sh output)
                            and compare with inputs/darling-measure.json; also runs I02's own
                            table verifier on it
  verify.py i03 I03_OUT [I03_DIR]
                            regenerate I03's sweep table from the artifact with I03's own
                            sweep_table.py (I03_DIR: its directory, default the merged path)
                            and compare with the I03 table decide.py uses
Each prints REJECT lines and exits 1 on any difference.

Compared fields: everything decide.py reads, and the per-file licence list.
I03's objects_sha256 is not compared: CF's CFVersion.c embeds
__DATE__/__TIME__, so a rebuild never matches it (reported to the coordinator).
"""
import json, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import decide  # noqa: E402

I03_FIELDS = ("tag", "commit", "units", "compiled", "failed", "excluded", "unsupported",
              "first_cause", "link", "scan_excluded", "loads_on_tirol", "files")


def diff_darling(have, got):
    bad = []
    if have.get("darling_rev") != got.get("darling_rev"):
        bad.append("REJECT darling_rev: %s != %s" % (have.get("darling_rev"), got.get("darling_rev")))
    for lib in sorted(set(have["rows"]) | set(got["rows"])):
        a, b = have["rows"].get(lib), got["rows"].get(lib)
        if a is None or b is None:
            bad.append("REJECT %s: row only in %s" % (lib, "measured" if a is None else "committed"))
            continue
        for k in sorted(set(a) | set(b)):
            if a.get(k) != b.get(k):
                bad.append("REJECT %s %s: committed %s, measured %s" % (lib, k, str(a.get(k))[:80], str(b.get(k))[:80]))
    return bad


def diff_i03(have, got):
    bad = []
    a = {r["name"]: r for r in have["rows"]}
    b = {r["name"]: r for r in got["rows"]}
    for n in sorted(set(a) | set(b)):
        if n not in a or n not in b:
            bad.append("REJECT %s: row only in %s" % (n, "measured" if n not in a else "committed"))
            continue
        for k in I03_FIELDS:
            if a[n].get(k) != b[n].get(k):
                bad.append("REJECT %s %s: committed %s, measured %s" % (n, k, a[n].get(k), b[n].get(k)))
    return bad


def i02(out):
    with tempfile.TemporaryDirectory() as t:
        dest = os.path.join(t, "m.json")
        subprocess.run([sys.executable, "-I", os.path.join(HERE, "measure.py"), "darling", out, dest], check=True)
        got = json.load(open(dest))
        with open(os.path.join(t, "darling-source-licences.json")) as f:
            got_files = json.load(f)["files"]
    bad = diff_darling(decide.load("research/userland-choice/inputs/darling-measure.json"), got)
    have_files = decide.load("research/userland-choice/inputs/darling-source-licences.json")["files"]
    for f in sorted(set(have_files) | set(got_files)):
        if have_files.get(f) != got_files.get(f):
            bad.append("REJECT licence of %s: committed %s, measured %s" % (f, have_files.get(f), got_files.get(f)))
    r = subprocess.run(["sh", os.path.join(REPO, "research/darling-userland/check.sh")],
                       env=dict(os.environ, RESULTS=out), capture_output=True, text=True)
    if r.returncode:
        bad.append("REJECT I02 check.sh on the artifact: exit %d: %s" % (r.returncode, r.stdout.strip()[-300:]))
    return bad


def i03(out, tool_dir):
    i03_path = decide.I03_MERGED if os.path.exists(decide.rel(decide.I03_MERGED)) else decide.I03_SNAPSHOT
    with tempfile.TemporaryDirectory() as t:
        subprocess.run([sys.executable, "-I", os.path.join(tool_dir, "sweep_table.py"), "table", out,
                        os.path.join(t, "t.json"), os.path.join(t, "t.md")], check=True)
        got = json.load(open(os.path.join(t, "t.json")))
    bad = diff_i03(decide.load(i03_path), got)
    # Licence files named in APPLE_LICENCE are the ones I03's artifact holds.
    for name, lic in sorted(decide.APPLE_LICENCE.items()):
        src = os.path.join(out, "src", name)
        heads = {}
        for f in ("APPLE_LICENSE", "LICENSE"):
            p = os.path.join(src, f)
            if os.path.exists(p):
                heads[f] = open(p, errors="replace").read(200)
        if lic == "APSL-2.0":
            ok = "APPLE PUBLIC SOURCE LICENSE" in heads.get("APPLE_LICENSE", "") and "Version 2.0" in heads["APPLE_LICENSE"]
        elif lic == "Apache-2.0":
            ok = "Apache License" in heads.get("LICENSE", "")
        else:
            ok = not heads
        if not ok:
            bad.append("REJECT %s licence: recorded %s, files %s" % (name, lic, sorted(heads)))
    return bad


def main():
    a = sys.argv[1:]
    if len(a) == 2 and a[0] == "i02":
        bad = i02(a[1])
    elif len(a) in (2, 3) and a[0] == "i03":
        bad = i03(a[1], a[2] if len(a) == 3 else os.path.join(REPO, "research/apple-oss-userland"))
    else:
        sys.exit(__doc__)
    for b in bad:
        print(b)
    print("verify %s: %s" % (a[0], "FAIL" if bad else "PASS"))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
