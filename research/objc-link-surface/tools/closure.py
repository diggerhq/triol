#!/usr/bin/env python3
"""Link closure of the N01 darling-foundation pool.

Usage: closure.py <results dir> <E04 matrix.tsv> [--surface X.tbd] [--out DIR] [--check]

Inputs in <results dir>: symbols.tsv (extract.py), objc-surface.tsv
(surface.py), failures.tsv (extract.py) and libobjc.tbd (tbd.py, or the
--surface override). Each part of the stack (darling-foundation,
darling-corefoundation, darling-cfnetwork, darling-coreautolayout) imports
the symbols it references and does not define. Every imported symbol gets
exactly one category, first match wins:

  candidate   defined by another part of the pool
  objc-abi    in the objc surface (public header or compiler ABI) and exported by the stub
  objc-spi    in the objc surface (objc4 private header) and exported by the stub
  libsystem   in E04's /usr/lib/libSystem.B.dylib list
  unresolved  anything else; `hint` says what is known about it

Writes closure.tsv and closure.json. --check regenerates both in memory
and fails (exit 1, DRIFT) when the committed files differ in any byte,
including every count.

closure.json also lists `multiply_defined`: symbols with a strong
definition in more than one part (compiler-emitted protocol records and
block helpers excluded). Within one flat link these are duplicate-symbol
errors; across dylib boundaries (how the parts ship) they are not.
"""
import collections, hashlib, json, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tbd as tbdmod  # noqa: E402

LIBSYSTEM = "/usr/lib/libSystem.B.dylib"
# Compiler-emitted private/weak definitions that every object may carry;
# a second copy of these is not a link conflict.
COMPILER_WEAK = re.compile(r"^(__OBJC_(LABEL_)?PROTOCOL_|___block_descriptor|___copy_helper|___destroy_helper)")
CATS = ["candidate", "objc-abi", "objc-spi", "libsystem", "unresolved"]


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def compute(res, matrix, surface_tbd):
    symbols = tbdmod.read_tsv(os.path.join(res, "symbols.tsv"))
    surface = {r["symbol"]: r for r in tbdmod.read_tsv(os.path.join(res, "objc-surface.tsv"))}
    fails = tbdmod.read_tsv(os.path.join(res, "failures.tsv"))
    stub = tbdmod.parse(surface_tbd)
    e04 = collections.defaultdict(set)
    for r in tbdmod.read_tsv(matrix):
        e04[r["symbol"]].add(r["lib"])
    failed_stems = collections.defaultdict(list)
    for f in fails:
        failed_stems[os.path.splitext(os.path.basename(f["file"]))[0]].append(f["file"])

    defined = collections.defaultdict(set)   # symbol -> parts
    imports = collections.defaultdict(dict)  # symbol -> {part: nfiles}
    for r in symbols:
        if r["state"] == "D":
            defined[r["symbol"]].add(r["part"])
    for r in symbols:
        if r["state"] == "U":
            imports[r["symbol"]][r["part"]] = int(r["nfiles"])

    rows = []
    for s in sorted(imports):
        refs = imports[s]
        srf = surface.get(s)
        if defined[s]:
            cat, basis = "candidate", ",".join(sorted(defined[s]))
        elif srf and s in stub:
            cat = "objc-spi" if srf["tier"] == "spi" else "objc-abi"
            basis = "%s:%s" % (srf["basis"], srf["header"])
        elif LIBSYSTEM in e04.get(s, ()):
            cat, basis = "libsystem", "e04"
        else:
            cat, basis = "unresolved", hint(s, srf, e04, failed_stems)
        rows.append((s, cat, basis, ",".join(sorted(refs)), sum(refs.values())))

    counts = collections.Counter(r[1] for r in rows)
    per_part = {}
    for s, cat, _, parts, _ in rows:
        for p in parts.split(","):
            per_part.setdefault(p, collections.Counter())[cat] += 1
    unresolved_hints = collections.Counter(r[2].split(":")[0] for r in rows if r[1] == "unresolved")
    report = {
        "v": 0,
        "candidate": "darling-foundation (N01 pool: darling-foundation, darling-corefoundation, darling-cfnetwork, darling-coreautolayout)",
        "target": "arm64-apple-macosx11",
        "inputs": {
            "symbols.tsv": sha(os.path.join(res, "symbols.tsv")),
            "objc-surface.tsv": sha(os.path.join(res, "objc-surface.tsv")),
            "failures.tsv": sha(os.path.join(res, "failures.tsv")),
            "stub": sha(surface_tbd),
            "e04_matrix": sha(matrix),
        },
        "objects_failed": len(fails),
        "imported_symbols": len(rows),
        "counts": {c: counts.get(c, 0) for c in CATS},
        "external": len(rows) - counts.get("candidate", 0),
        "per_part": {p: {c: v.get(c, 0) for c in CATS} for p, v in sorted(per_part.items())},
        "unresolved_by_hint": dict(sorted(unresolved_hints.items())),
        "multiply_defined": {s: sorted(p) for s, p in sorted(defined.items())
                             if len(p) > 1 and not COMPILER_WEAK.match(s)},
        "unresolved_objc": sorted(r[0] for r in rows if r[1] == "unresolved" and r[2].startswith("objc4-")),
    }
    if sum(report["counts"].values()) != report["imported_symbols"]:
        raise AssertionError("category counts do not sum to imported symbols")
    tsv = "symbol\tcategory\tbasis\tparts\tnfiles\n" + "".join("%s\t%s\t%s\t%s\t%d\n" % r for r in rows)
    return tsv, json.dumps(report, indent=1, sort_keys=True) + "\n"


def hint(s, srf, e04, failed_stems):
    if srf:
        return "objc4-%s-not-in-stub:%s" % (srf["tier"], srf["header"])
    libs = sorted(e04.get(s, ()))
    if libs:
        return "e04-other-lib:" + os.path.basename(libs[0])
    m = re.match(r"_OBJC_(?:METACLASS_|CLASS_|EHTYPE_)\$_(\w+)$", s)
    if m and m.group(1) in failed_stems:
        return "candidate-source-failed:" + failed_stems[m.group(1)][0]
    if re.match(r"_+(CF|kCF|NS|CFN|SC|kSC)", s):
        return "cf-or-framework-private"
    if re.match(r"_u[a-z]+_|_u_|_U[A-Z]+_", s):
        return "icu"
    if re.match(r"_+xpc_", s):
        return "xpc"
    return "none"


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    res, matrix = args[0], args[1]
    opts = sys.argv[1:]
    stub = opts[opts.index("--surface") + 1] if "--surface" in opts else os.path.join(res, "libobjc.tbd")
    out = opts[opts.index("--out") + 1] if "--out" in opts else res
    tsv, js = compute(res, matrix, stub)
    if "--check" in opts:
        bad = [n for n, t in (("closure.tsv", tsv), ("closure.json", js))
               if not os.path.exists(os.path.join(out, n)) or open(os.path.join(out, n)).read() != t]
        if bad:
            sys.exit("closure.py: DRIFT %s differ from a rerun" % ", ".join(bad))
        print("closure.py: closure.tsv and closure.json match a rerun")
        return
    os.makedirs(out, exist_ok=True)
    open(os.path.join(out, "closure.tsv"), "w").write(tsv)
    open(os.path.join(out, "closure.json"), "w").write(js)
    r = json.loads(js)
    print("imported", r["imported_symbols"], r["counts"])


if __name__ == "__main__":
    main()
