#!/usr/bin/env python3
"""Offline checks for research/gnustep-config (no fetch, needs only clang).

  check.py                      check the committed answer table and results
  check.py gsconfig FILE        static-assert a GSConfig.h against A02 facts
  check.py compare WANT GOT     reject results that differ from a fresh run

The static asserts compile for arm64-apple-macosx11 with -nostdinc: nothing
runs, and the values are checked both against A02 (spec/arm64/facts.json) and
against clang's own type sizes for the target.
"""
import json, os, re, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import a02

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CC = os.environ.get("CC", "clang")
TARGET = "arm64-apple-macosx11"
SIZES = {"SHORT": "short", "INT": "int", "LONG": "long", "LONG_LONG": "long long",
         "FLOAT": "float", "DOUBLE": "double", "VOIDP": "void *"}
PROBES = ("const", "header", "decl", "member", "type")
RESULT_FILES = ("answers.tsv", "build-files.tsv", "summary.json")


def read(p):
    with open(p) as f:
        return f.read()


def gsconfig_defines(text):
    """The GS_SIZEOF_* / GS_WORDS_BIGENDIAN defines of a GSConfig.h."""
    return dict(re.findall(r"^\s*#\s*define\s+(GS_SIZEOF_[A-Z_]+|GS_WORDS_BIGENDIAN)\s+(\S+)", text, re.M))


def static_asserts(defs):
    """Compile the defines against A02 and the target; return a list of failures."""
    facts = a02.derived()
    need = ["GS_SIZEOF_" + k for k in SIZES] + ["GS_WORDS_BIGENDIAN"]
    errs = ["missing #define " + n for n in need if n not in defs]
    if errs:
        return errs
    big = {"little": 0, "big": 1}[facts["target.byte_order"][0]]
    lines = ["#define %s %s" % kv for kv in sorted(defs.items())]
    checks = [("GS_SIZEOF_VOIDP == %d" % facts["ptr64"][0], "A02: " + facts["ptr64"][1]),
              ("GS_SIZEOF_LONG == %d" % facts["lp64"][0], "A02: " + facts["lp64"][1]),
              ("GS_WORDS_BIGENDIAN == %d" % big, "A02: " + facts["target.byte_order"][1])]
    checks += [("GS_SIZEOF_%s == sizeof(%s)" % (k, t), "clang %s sizeof(%s)" % (TARGET, t)) for k, t in SIZES.items()]
    for i, (e, why) in enumerate(checks):
        lines.append('_Static_assert(%s, "CHK%d");' % (e, i))
    r = subprocess.run([CC, "-target", TARGET, "-ffreestanding", "-nostdinc", "-fsyntax-only", "-x", "c", "-"],
                       input="\n".join(lines) + "\n", capture_output=True, text=True)
    bad = sorted({int(m) for m in re.findall(r"static assertion failed.*?CHK(\d+)", r.stderr)})
    out = ["static assert failed: %s (%s)" % checks[i] for i in bad]
    if r.returncode != 0 and not out:
        out.append("static assert compile failed: " + r.stderr.strip()[:500])
    return out


def check_answers(ans):
    errs = []
    for sec in ("cflags", "gsconfig", "guiversion", "base", "gui"):
        for q, a in ans.get(sec, {}).items():
            kinds = [k for k in ("set", "same", "a02") + PROBES if k in a]
            if len(kinds) != 1:
                errs.append("%s.%s: needs exactly one of set/same/a02/probe, has %s" % (sec, q, kinds))
            elif kinds[0] == "set" and not str(a.get("src", "")).strip():
                errs.append("%s.%s: table answer without src" % (sec, q))
            elif kinds[0] in PROBES and "expect" not in a:
                errs.append("%s.%s: probe without recorded expect" % (sec, q))
            elif kinds[0] == "a02" and a["a02"] not in a02.derived():
                errs.append("%s.%s: unknown A02 fact %s" % (sec, q, a["a02"]))
    return errs


def check_results(d):
    errs = []
    rows = [l.rstrip("\n").split("\t") for l in read(os.path.join(d, "answers.tsv")).splitlines(True) if not l.startswith("#")]
    for r in rows:
        if len(r) != 5 or not r[4].strip():
            errs.append("answers.tsv: row without source: %r" % (r,))
    gs = {r[1]: json.loads(r[2]) for r in rows if r[0] == "gsconfig"}
    # GSConfig.h.in maps @ac_cv_sizeof_*@ / @GS_WORDS_BIGENDIAN@ to these defines.
    defs = {"GS_SIZEOF_" + k: gs.get("ac_cv_sizeof_" + k.lower()) for k in SIZES}
    defs["GS_WORDS_BIGENDIAN"] = gs.get("GS_WORDS_BIGENDIAN")
    errs += ["answers.tsv: " + e for e in static_asserts({k: str(v) for k, v in defs.items() if v is not None})]

    s = json.loads(read(os.path.join(d, "summary.json")))
    files = [l.rstrip("\n").split("\t") for l in read(os.path.join(d, "build-files.tsv")).splitlines(True) if not l.startswith("#")]
    counts = {}
    for f in files:
        if len(f) != 5 or f[2] not in ("ok", "fail") or (f[2] == "ok") == bool(f[4]):
            errs.append("build-files.tsv: malformed row %r" % (f[:3],))
            continue
        c = counts.setdefault(f[0], {"ok": 0, "total": 0})
        c["ok"] += f[2] == "ok"
        c["total"] += 1
    if s.get("counts") != counts:
        errs.append("summary.json counts %s do not match build-files.tsv %s" % (s.get("counts"), counts))
    st = {f[1]: f[2] for f in files if len(f) == 5}
    for t, v in s.get("required", {}).items():
        if st.get(t, "missing") != v:
            errs.append("summary.json required %s=%s but build-files.tsv has %s" % (t, v, st.get(t, "missing")))
    if len(s.get("required", {})) != 4:
        errs.append("summary.json must list the four required TUs")
    if s.get("subset"):
        errs.append("summary.json is from a GSC_ONLY subset run")
    return errs


def compare(want, got):
    errs = []
    for n in RESULT_FILES:
        a, b = read(os.path.join(want, n)), read(os.path.join(got, n))
        if a != b:
            al, bl = a.splitlines(), b.splitlines()
            diff = [(x, y) for x, y in zip(al, bl) if x != y][:3] or [("%d lines" % len(al), "%d lines" % len(bl))]
            errs.append("%s not reproduced by the script: %s" % (n, "; ".join("%r != %r" % (x[:120], y[:120]) for x, y in diff)))
    return errs


def main(argv):
    if argv[:1] == ["gsconfig"]:
        errs = static_asserts(gsconfig_defines(read(argv[1])))
    elif argv[:1] == ["compare"]:
        errs = compare(argv[1], argv[2])
    else:
        errs = check_answers(json.loads(read(os.path.join(HERE, "answers.json"))))
        errs += check_results(os.path.join(HERE, "results"))
    for e in errs:
        print("FAIL", e, file=sys.stderr)
    if not errs:
        print("ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
