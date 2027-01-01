#!/usr/bin/env python3
"""Link the minimal Foundation consumer with ld64.lld and record the outcome.

Usage: link.py <build.json> <obj dir> <consumer.o> <results dir> <scratch dir> <E04 matrix.tsv> [--check]

<build.json> and <obj dir> come from N01's compile.py (objects named
sha256(rel)[:16].o). The darling-foundation part's objects go into one
archive, so only the members the consumer needs are pulled in. The sibling
parts (CoreFoundation, CFNetwork, CoreAutoLayout) and libSystem are text
stubs from tests/fixtures.py; the objc runtime is results/libobjc.tbd.

Runs, all with --error-limit=0:
  strict    no deferrals. Every undefined name it reports is written to
            link-undefined.tsv with its closure.tsv category; an undefined
            name the closure does not call unresolved is an error here.
  relaxed   the strict undefined names deferred one by one with -U. Must
            link; the objc imports of the consumer must bind to
            /usr/lib/libobjc.A.dylib.
  negative  relaxed again with _objc_msgSend, then _objc_getClass, removed
            from libobjc.tbd. Must fail naming that symbol, and closure.py
            run against the mutated stub must mark it unresolved.

Writes link.json and link-undefined.tsv (no paths, no times); --check
compares a rerun with the committed files byte for byte.
"""
import collections, hashlib, json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import closure as closuremod  # noqa: E402
import tbd as tbdmod  # noqa: E402

LD = os.environ.get("LD64", "ld64.lld")
NM = os.environ.get("NM", "llvm-nm")
BASE = ["-arch", "arm64", "-platform_version", "macos", "11.0", "11.0", "--error-limit=0"]
FIXTURES = ["CoreFoundation.tbd", "CFNetwork.tbd", "CoreAutoLayout.tbd"]
NEGATIVES = ["_objc_msgSend", "_objc_getClass"]
LD_PREFIX = "ld64.lld: error:"


def part(rel):
    top = rel.split("/")[0]
    return "darling-coreautolayout" if top == "darling-cocotron" else top


def run(cmd):
    p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    return p.returncode, p.stdout


def undefined(log):
    return sorted(set(re.findall(r"error: undefined symbol: (\S+)", log)))


def ld(scratch, consumer, stub, out, defer=()):
    libs = [os.path.join(scratch, f) for f in FIXTURES + ["libSystem.tbd"]]
    cmd = [LD] + BASE + ["-o", os.path.join(scratch, out), consumer,
                         os.path.join(scratch, "libFoundation.a"), stub] + libs
    for s in defer:
        cmd += ["-U", s]
    return run(cmd)


def bindings(path):
    """symbol -> library short name for the consumer's undefined imports."""
    rc, out = run([NM, "-m", path])
    if rc:
        raise SystemExit("link.py: llvm-nm -m failed:\n" + out)
    got = {}
    for line in out.splitlines():
        m = re.match(r"\s+\(undefined\) (?:weak )?external (\S+) \((.*)\)$", line)
        if m:
            got[m.group(1)] = m.group(2)
    return got


def compute(build, objdir, consumer, res, scratch, matrix):
    os.makedirs(scratch, exist_ok=True)
    rc, out = run([sys.executable, "-I", os.path.join(HERE, "..", "tests", "fixtures.py"), res, scratch])
    if rc:
        raise SystemExit(out)
    b = json.load(open(build))
    objs = sorted(os.path.join(objdir, hashlib.sha256(f["file"].encode()).hexdigest()[:16] + ".o")
                  for f in b["files"]["darling-foundation"] if f["ok"] and part(f["file"]) == "darling-foundation")
    ar = os.path.join(scratch, "libFoundation.a")
    if os.path.exists(ar):
        os.remove(ar)
    rc, out = run([os.environ.get("AR", "llvm-ar"), "rcsD", ar] + objs)
    if rc:
        raise SystemExit(out)
    stub = os.path.join(res, "libobjc.tbd")
    closure = {r["symbol"]: r for r in tbdmod.read_tsv(os.path.join(res, "closure.tsv"))}

    # strict
    rc_s, log_s = ld(scratch, consumer, stub, "strict.out")
    und = undefined(log_s)
    other = [l for l in log_s.splitlines() if l.startswith(LD_PREFIX) and "undefined symbol" not in l]
    rows, bad = [], []
    for s in und:
        r = closure.get(s)
        cat, basis = (r["category"], r["basis"]) if r else ("not-in-closure", "")
        if cat != "unresolved":
            bad.append(s)
        rows.append((s, cat, basis))
    if bad:
        raise SystemExit("link.py: strict link left names the closure does not call unresolved: %s" % bad)

    # relaxed
    rc_r, log_r = ld(scratch, consumer, stub, "relaxed.out", und)
    if rc_r:
        raise SystemExit("link.py: relaxed link failed:\n" + log_r)
    bind = bindings(os.path.join(scratch, "relaxed.out"))
    cons = set(run([NM, "-u", "-j", consumer])[1].split())
    objc_binds = {s: bind.get(s, "defined-in-image") for s in sorted(cons)}
    exported = tbdmod.parse(stub)
    wrong = [s for s in cons if s in exported and bind.get(s) != "from libobjc"]
    if wrong:
        raise SystemExit("link.py: objc imports not bound to libobjc: %s" % wrong)

    # negatives
    negs = []
    text = open(stub).read()
    for sym in NEGATIVES:
        mut = os.path.join(scratch, "libobjc-no%s.tbd" % sym)
        cut = "".join(l for l in text.splitlines(True) if l.strip() != "- '%s'" % sym)
        if cut == text:
            raise SystemExit("link.py: %s not in stub, negative is vacuous" % sym)
        open(mut, "w").write(cut)
        rc_n, log_n = ld(scratch, consumer, mut, "neg.out", und)
        tsv, _ = closuremod.compute(res, matrix, mut)
        row = [l.split("\t") for l in tsv.splitlines() if l.startswith(sym + "\t")]
        negs.append({"removed": sym, "link_rc": rc_n, "link_undefined": undefined(log_n),
                     "closure": row[0][1] + " " + row[0][2] if row else "not imported"})
    return objs, rows, other, rc_s, rc_r, objc_binds, negs


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    build, objdir, consumer, res, scratch, matrix = args
    objs, rows, other, rc_s, rc_r, cons, negs = compute(build, objdir, consumer, res, scratch, matrix)
    hints = collections.Counter(b.split(":")[0] for _, _, b in rows)
    lld_version = run([LD, "--version"])[1].strip().splitlines()[0]
    report = {
        "v": 0,
        "ld": lld_version,
        "consumer": "tests/consumer.m",
        "foundation_objects": len(objs),
        "inputs": {
            "libobjc.tbd": closuremod.sha(os.path.join(res, "libobjc.tbd")),
            "closure.tsv": closuremod.sha(os.path.join(res, "closure.tsv")),
            "symbols.tsv": closuremod.sha(os.path.join(res, "symbols.tsv")),
        },
        "strict": {"rc": rc_s, "undefined": len(rows), "undefined_by_hint": dict(sorted(hints.items())),
                   "undefined_objc": [s for s, _, b in rows if b.startswith("objc4-")],
                   "other_errors": len(other)},
        "relaxed": {"rc": rc_r, "deferred": len(rows), "consumer_imports": cons},
        "negatives": negs,
    }
    js = json.dumps(report, indent=1, sort_keys=True) + "\n"
    tsv = "symbol\tcategory\tbasis\n" + "".join("%s\t%s\t%s\n" % r for r in rows)
    for n in negs:
        if n["link_rc"] == 0 or n["link_undefined"] != [n["removed"]] or not n["closure"].startswith("unresolved objc4-"):
            raise SystemExit("link.py: negative without %s did not fail on exactly that name: %s" % (n["removed"], n))
    if "--check" in sys.argv:
        bad = [n for n, t in (("link.json", js), ("link-undefined.tsv", tsv))
               if not os.path.exists(os.path.join(res, n)) or open(os.path.join(res, n)).read() != t]
        if bad:
            sys.exit("link.py: DRIFT %s differ from a rerun" % ", ".join(bad))
        print("link.py: link.json and link-undefined.tsv match a rerun")
        return
    open(os.path.join(res, "link.json"), "w").write(js)
    open(os.path.join(res, "link-undefined.tsv"), "w").write(tsv)
    print("strict rc=%d undefined=%d (all closure-unresolved); relaxed rc=%d; negatives %s"
          % (rc_s, len(rows), rc_r, [(n["removed"], n["link_rc"]) for n in negs]))


if __name__ == "__main__":
    main()
