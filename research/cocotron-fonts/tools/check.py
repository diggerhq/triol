#!/usr/bin/env python3
"""N01-2-3 checker.

  check.py verify
      Offline. Recount from base/ (N01-2's table) and results/fonts-files.tsv
      and require results/build-files.tsv and results/summary.json to match
      exactly (REJECT <path>: committed X, reproduced Y). Require the
      positives in results/fonts-files.tsv: every FreeType-blocked TU ok, no
      FreeType header read, NSFont.m defining NSFont, and every backend
      symbol an object leaves undefined declared by include/.
  check.py full DIR
      DIR is a tools/fetch.sh scratch tree. Require base/ byte-equal to the
      pinned N01-2 files; positive: rebuild the fonts table, byte-equal to
      results/fonts-files.tsv; negative: N01-2's unchanged command (no
      include/, so Cocotron's header and <ft2build.h>) restores N01-2's
      recorded first error for every TU; cross-check: N01-2's summarize.py on
      the merged table equals our recount; the stub built for arm64 is a thin
      MH_OBJECT defining every backend symbol the objects leave undefined.
"""
import hashlib, json, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import recount, stubcheck  # noqa: E402

RES = os.path.join(HERE, "results")
MATRIX = os.path.normpath(os.path.join(HERE, "..", "v2-demand", "matrix.tsv"))
FT_ERROR = "error: 'ft2build.h' file not found"
EXPECT_TUS = 5


def diff(a, b, path=""):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            yield from diff(a.get(k), b.get(k), path + "/" + str(k))
    elif a != b:
        yield path or "/", a, b


def positives(font_rows):
    errs = []
    if len(font_rows) != EXPECT_TUS:
        errs.append("REJECT positive: %d FreeType-blocked TUs, want %d" % (len(font_rows), EXPECT_TUS))
    declared = {d[0] for d in stubcheck.declarations()}
    for r in font_rows:
        if r["status"] != "ok":
            errs.append("REJECT positive: %s %s: %s" % (r["file"], r["status"], r["first_error"]))
        if r["freetype_headers_read"] != "-":
            errs.append("REJECT positive: %s read FreeType headers %s" % (r["file"], r["freetype_headers_read"]))
        und = set() if r["backend_undefined"] == "-" else set(r["backend_undefined"].split(","))
        if und - declared:
            errs.append("REJECT positive: %s leaves undeclared backend symbols %s" % (r["file"], sorted(und - declared)))
    nsfont = [r for r in font_rows if r["file"] == "AppKit/NSFont.m"]
    if not nsfont or "NSFont" not in nsfont[0]["classes"].split(","):
        errs.append("REJECT positive: NSFont.m does not define _OBJC_CLASS_$_NSFont")
    return errs


def verify(fonts=None, build=None, summary=None, matrix=MATRIX):
    fonts = fonts or os.path.join(RES, "fonts-files.tsv")
    build = build or os.path.join(RES, "build-files.tsv")
    summary = summary or os.path.join(RES, "summary.json")
    _h, font_rows = recount.read_tsv(fonts)
    errs = positives(font_rows)
    rows, again = recount.recount(fonts, matrix)
    with tempfile.TemporaryDirectory() as t:
        recount.write(rows, again, t)
        with open(os.path.join(t, "build-files.tsv"), "rb") as a, open(build, "rb") as b:
            if a.read() != b.read():
                errs.append("REJECT results/build-files.tsv: committed table differs from the merged N01-2 table")
    with open(summary) as f:
        committed = json.load(f)
    for path, c, r in diff(committed, again):
        errs.append("REJECT %s: committed %s, reproduced %s" % (path, json.dumps(c), json.dumps(r)))
    return errs


def run(cmd, **kw):
    print("+ " + " ".join(cmd), flush=True)
    return subprocess.run(cmd, check=True, **kw)


def full(d):
    errs = []
    with open(os.path.join(HERE, "pins.json")) as f:
        pin = json.load(f)["n01_2"]
    n012 = os.path.join(d, "n01-2", pin["path"])
    src = os.path.join(d, "src")
    for dst, c in sorted(pin["copied"].items()):
        with open(os.path.join(n012, c["from"]), "rb") as a, open(os.path.join(HERE, dst), "rb") as b:
            same = a.read() == b.read()
        print("base %-24s == N01-2 %s@%s: %s" % (dst, c["from"], pin["rev"][:7], same))
        if not same:
            errs.append("REJECT %s differs from the pinned N01-2 file" % dst)
    work = tempfile.mkdtemp(prefix="n0123-")
    me = os.path.join(HERE, "tools", "measure.py")
    pos = os.path.join(work, "fonts-files.tsv")
    run([sys.executable, "-I", me, n012, src, os.path.join(work, "pos"), pos])
    with open(pos, "rb") as a, open(os.path.join(RES, "fonts-files.tsv"), "rb") as b:
        same = a.read() == b.read()
    print("positive rebuild == results/fonts-files.tsv: %s" % same)
    if not same:
        errs.append("REJECT positive: rebuilt fonts table differs from results/fonts-files.tsv")
    _h, rows = recount.read_tsv(pos)
    errs += positives(rows)
    neg = os.path.join(work, "negative.tsv")
    run([sys.executable, "-I", me, n012, src, os.path.join(work, "neg"), neg, "--no-fonts"])
    _h, nrows = recount.read_tsv(neg)
    for r in nrows:
        print("negative %-28s %s: %s" % (r["file"], r["status"], r["first_error"]))
        if r["status"] != "fail" or r["first_error"] != FT_ERROR:
            errs.append("REJECT negative: %s without include/ gave %s %r, want N01-2's %r" % (
                r["file"], r["status"], r["first_error"], FT_ERROR))
    if len(nrows) != EXPECT_TUS:
        errs.append("REJECT negative: %d TUs" % len(nrows))
    # Cross-check the recount against N01-2's own summarize.py.
    mdir = os.path.join(work, "recount")
    os.makedirs(mdir)
    mrows, mine = recount.recount(pos, MATRIX)
    recount.write(mrows, mine, mdir)
    theirs_p = os.path.join(mdir, "n01-2-summarize.json")
    run([sys.executable, "-I", os.path.join(n012, "tools", "summarize.py"), os.path.join(mdir, "build-files.tsv"), MATRIX, theirs_p])
    with open(theirs_p) as f:
        theirs = json.load(f)
    mine = dict(mine)
    mine.pop("delta_vs_n01_2")
    same = mine == theirs
    print("recount == N01-2 summarize.py on the merged table: %s" % same)
    if not same:
        errs.append("REJECT recount: differs from N01-2's summarize.py")
    # The stub for the target, and its coverage of what the objects need.
    cc, nm = os.environ.get("CC", "clang"), os.environ.get("NM", "llvm-nm")
    res = os.environ.get("CLANG_RESOURCE_DIR") or subprocess.check_output([cc, "-print-resource-dir"], text=True).strip()
    sdk = os.path.join(src, "darling", "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include")
    sobj = os.path.join(work, "font_backend_stub.o")
    run([cc, "-target", "arm64-apple-macosx11", "-nostdinc", "-isystem", res + "/include", "-isystem", sdk,
         "-I", os.path.join(HERE, "include"), "-std=c11", "-Wall", "-Werror", "-c",
         os.path.join(HERE, "stub", "font_backend_stub.c"), "-o", sobj])
    with open(sobj, "rb") as f:
        thin = struct.unpack("<4I", f.read(16)) == (0xfeedfacf, 0x100000c, 0, 1)
    defined = set(subprocess.run([nm, "-g", "--defined-only", "-j", sobj], check=True, capture_output=True, text=True).stdout.split())
    need = set()
    for r in rows:
        if r["backend_undefined"] != "-":
            need |= {"_" + s for s in r["backend_undefined"].split(",")}
    print("stub arm64 thin MH_OBJECT: %s; defines %d, objects need %d, missing %s" % (
        thin, len(defined), len(need), sorted(need - defined) or "none"))
    if not thin or need - defined:
        errs.append("REJECT stub: arm64 object not thin or missing %s" % sorted(need - defined))
    return errs


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "verify"
    errs = verify() if cmd == "verify" else full(sys.argv[2])
    for e in errs:
        print(e)
    print("%s: %s" % (cmd, "FAIL" if errs else "ok"))
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
