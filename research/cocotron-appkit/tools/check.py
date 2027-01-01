#!/usr/bin/env python3
"""N01-2 checker.

  check.py verify [BUILD.tsv SUMMARY.json]
      Rerun summarize.py on the committed per-file table and E04's matrix and
      require the committed summary to match exactly; also require the ticket's
      positives in the table. Any count the script does not reproduce is
      rejected (REJECT <path>: committed X, reproduced Y).
  check.py positive SRC WORK
      Compile NSApplication.m, NSWindow.m, NSView.m and NSEvent.m with the shim;
      each must give a thin arm64 object, and llvm-nm must show
      _OBJC_CLASS_$_NSApplication defined.
  check.py negative SRC WORK
      Remove the __NSInitializeProcess line from a copy of the shim; NSApplication.m
      must then fail with clang's undeclared-function error naming it.
  check.py rebuild SRC WORK
      Rebuild the whole per-file table and require it byte-identical to
      results/build-files.tsv.
"""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import summarize  # noqa: E402
from measure import shim_hooks  # noqa: E402

RESULTS = os.path.join(HERE, "results")
MATRIX = os.path.normpath(os.path.join(HERE, "..", "v2-demand", "matrix.tsv"))
SHIM = os.path.join(HERE, "shim", "tirol_appkit_shim.h")
HOOK = "__NSInitializeProcess"
CORE = {"AppKit/NSApplication.m": "NSApplication", "AppKit/NSWindow.m": "NSWindow",
        "AppKit/NSView.m": "NSView", "AppKit/NSEvent.subproj/NSEvent.m": "NSEvent"}
NEG_ERROR = "error: call to undeclared function '%s'" % HOOK


def diff(a, b, path=""):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            yield from diff(a.get(k), b.get(k), path + "/" + str(k))
    elif a != b:
        yield path or "/", a, b


def verify(build_p, summary_p, matrix_p=MATRIX):
    """Return a list of rejection lines (empty when everything reproduces)."""
    errs = []
    build = summarize.read_build(build_p)
    rows = {r["file"]: r for r in build}
    for f, cls in CORE.items():
        r = rows.get(f)
        if not r or r["status"] != "ok" or cls not in r["classes"]:
            errs.append("REJECT positive: %s does not compile to an object defining %s" % (f, cls))
    with open(os.path.join(HERE, "subsystems.json")) as f:
        rules = json.load(f)
    again = summarize.summarize(build, summarize.read_demand(matrix_p), rules, shim_hooks(SHIM))
    with open(matrix_p, "rb") as f:
        import hashlib
        again["inputs"] = {"e04_matrix_sha256": hashlib.sha256(f.read()).hexdigest()}
    with open(summary_p) as f:
        committed = json.load(f)
    for path, c, r in diff(committed, again):
        errs.append("REJECT %s: committed %s, reproduced %s" % (path, json.dumps(c), json.dumps(r)))
    return errs


def measure(src, work, out, shim, only):
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "tools", "measure.py"), src, work, out,
                    "--shim", shim, "--only", only], check=True, stdout=subprocess.DEVNULL)
    return {r["file"]: r for r in summarize.read_build(out)}


def positive(src, work):
    rows = measure(src, work, os.path.join(work, "positive.tsv"), SHIM,
                   r"^AppKit/(NSApplication|NSWindow|NSView|NSEvent\.subproj/NSEvent)\.m$")
    ok = True
    for f in CORE:
        st = rows.get(f, {}).get("status")
        print("positive %-36s %s" % (f, st))
        ok &= st == "ok"
    import hashlib
    obj = os.path.join(work, "obj", hashlib.sha256(b"AppKit/NSApplication.m").hexdigest()[:16] + ".o")
    nm = os.environ.get("NM", "llvm-nm")
    d = subprocess.run([nm, "-g", "--defined-only", "-j", obj], capture_output=True, text=True).stdout.split()
    has = "_OBJC_CLASS_$_NSApplication" in d
    print("positive llvm-nm NSApplication.o defines _OBJC_CLASS_$_NSApplication: %s" % has)
    return ok and has


def negative(src, work):
    os.makedirs(work, exist_ok=True)
    neg = os.path.join(work, "shim-without-%s.h" % HOOK)
    with open(SHIM) as f:
        lines = f.readlines()
    kept = [l for l in lines if "/* hook: %s */" % HOOK not in l]
    if len(kept) != len(lines) - 1:
        print("negative: shim does not declare %s on exactly one line" % HOOK)
        return False
    with open(neg, "w") as f:
        f.writelines(kept)
    r = measure(src, work, os.path.join(work, "negative.tsv"), neg, r"^AppKit/NSApplication\.m$")["AppKit/NSApplication.m"]
    print("negative NSApplication.m without %s: %s: %s" % (HOOK, r["status"], r["first_error"]))
    return r["status"] == "fail" and r["first_error"].startswith(NEG_ERROR)


def rebuild(src, work):
    out = os.path.join(work, "build-files.tsv")
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "tools", "measure.py"), src, work, out], check=True)
    with open(out, "rb") as a, open(os.path.join(RESULTS, "build-files.tsv"), "rb") as b:
        same = a.read() == b.read()
    print("rebuild matches results/build-files.tsv: %s" % same)
    return same


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "verify"
    if cmd == "verify":
        b = sys.argv[2] if len(sys.argv) > 2 else os.path.join(RESULTS, "build-files.tsv")
        s = sys.argv[3] if len(sys.argv) > 3 else os.path.join(RESULTS, "summary.json")
        errs = verify(b, s)
        for e in errs:
            print(e)
        print("verify: %s" % ("FAIL" if errs else "ok"))
        return 1 if errs else 0
    fn = {"positive": positive, "negative": negative, "rebuild": rebuild}[cmd]
    ok = fn(sys.argv[2], sys.argv[3])
    print("%s: %s" % (cmd, "ok" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
