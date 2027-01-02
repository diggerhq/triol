#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""N01-1-1 objc4 compat layer check for libs-base NSObject.m, NSArray.m, NSDictionary.m.

Usage:
  layer.py offline                      gaps.json, patches, headers and committed results agree
  layer.py run GSC SRC WORK OUT RESULTS compile the TUs through the layer, once per control
  layer.py audit GSC SRC WORK OUT       every patched IMP cast equals the selector's declaration
  layer.py compare COMMITTED FRESH      a fresh run reproduces results/controls.json

GSC is N01-1's research/gnustep-config directory (its tools build the compile
command); SRC, OUT are its fetch.sh and gen.py directories; WORK is scratch.
Nothing here runs target code. Exit 0 only when every expectation holds.
"""
import hashlib, json, os, re, shutil, struct, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LAYER = os.path.join(HERE, "layer.json")
GAPS = os.path.join(HERE, "gaps.json")
PREFIX = "GSObjC4Compat.h"
MH = (0xfeedfacf, 0x0100000c, 0, 1)  # MH_MAGIC_64, CPU_TYPE_ARM64, subtype ALL, MH_OBJECT


def load(p):
    with open(p) as f:
        return json.load(f)


def sha256(data):
    return hashlib.sha256(data if isinstance(data, bytes) else data.encode()).hexdigest()


# ---- strict unified-diff applier (no fuzz, no offset: context must match exactly)

def parse_patch(text):
    """Return (old_path, new_path, hunks); hunk = (old_start, old_lines, new_lines)."""
    lines = text.split("\n")
    i = 0
    while i < len(lines) and not lines[i].startswith("--- "):
        i += 1
    if i + 1 >= len(lines) or not lines[i + 1].startswith("+++ "):
        raise ValueError("no unified diff header")
    old, new = lines[i][4:].split("\t")[0], lines[i + 1][4:].split("\t")[0]
    i += 2
    hunks = []
    while i < len(lines):
        m = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", lines[i])
        if not m:
            if lines[i] == "" and i == len(lines) - 1:
                break
            raise ValueError("line %d: expected hunk header: %r" % (i + 1, lines[i]))
        ocount = int(m.group(2) or 1)
        ncount = int(m.group(4) or 1)
        i += 1
        olds, news = [], []
        while len(olds) < ocount or len(news) < ncount:
            if i >= len(lines):
                raise ValueError("truncated hunk")
            l = lines[i]
            if l == "":
                raise ValueError("truncated hunk")
            tag, body = l[:1], l[1:]
            if tag == " ":
                olds.append(body); news.append(body)
            elif tag == "-":
                olds.append(body)
            elif tag == "+":
                news.append(body)
            elif tag == "\\":
                pass
            else:
                raise ValueError("line %d: bad hunk line %r" % (i + 1, l))
            i += 1
        if len(olds) != ocount or len(news) != ncount:
            raise ValueError("hunk line counts disagree with header")
        hunks.append((int(m.group(1)), olds, news))
    return old, new, hunks


def apply_patch(text, original):
    _, _, hunks = parse_patch(text)
    src = original.split("\n")
    out, pos = [], 0
    for start, olds, news in hunks:
        at = start - 1 if olds else start
        if at < pos or src[at:at + len(olds)] != olds:
            raise ValueError("hunk at line %d does not match the upstream file" % start)
        out += src[pos:at] + news
        pos = at + len(olds)
    return "\n".join(out + src[pos:])


def added_lines(text):
    _, _, hunks = parse_patch(text)
    olds = {l for _, o, _ in hunks for l in o}
    return [l for _, o, n in hunks for l in n if l not in olds]


# ---- layer variants

def strip_gap(header, gap):
    """Remove the fix for one gap from the prefix header text."""
    pat = re.compile(r"/\* GS_OBJC4_GAP %s begin.*?/\* GS_OBJC4_GAP %s end \*/\n" % (gap, gap), re.S)
    out, n = pat.subn("", header)
    if n != 1:
        raise ValueError("gap %s markers found %d times in %s" % (gap, n, PREFIX))
    return out


def make_variant(work, name, drop):
    """Copy include/ into WORK/variants/<name>, minus the dropped fix."""
    d = os.path.join(work, "variants", name)
    if os.path.exists(d):
        shutil.rmtree(d)
    shutil.copytree(os.path.join(HERE, "include"), d)
    if drop and drop.get("omit_file"):
        p = os.path.join(d, os.path.relpath(drop["omit_file"], "include"))
        if os.path.exists(p):  # already absent when a test removes the fix itself
            os.unlink(p)
    if drop and drop.get("strip_gap"):
        p = os.path.join(d, PREFIX)
        with open(p) as f:
            t = f.read()
        with open(p, "w") as f:
            f.write(strip_gap(t, drop["strip_gap"]))
    return d


# ---- compile environment from N01-1 (read-only)

def n011(gsc):
    sys.path.insert(0, os.path.join(gsc, "tools"))
    import env, compile as comp  # N01-1 modules
    return env, comp


def base_cmd(gsc, src, work, out):
    """N01-1's per-TU command for the gnustep-base candidate, minus the file."""
    env, comp = n011(gsc)
    flags, objinc = env.base_flags(src, work)
    cflags = load(os.path.join(out, "cflags.json"))
    c = [k for k in comp.CANDS if k["id"] == "gnustep-base"][0]
    incs = ["-I", out, "-I", os.path.join(out, c["config"]), "-I", comp.link_headers(src, work, c)]
    incs += [x for d in c["includes"] for x in ("-I", os.path.join(src, c["repo"], d))]
    defs = ["-D" + d for d in c["defines"]] + cflags
    return env, objinc + incs + defs + flags + ["-O0", "-w"]


def layer_flags(inc):
    return ["-I", inc, "-include", PREFIX]


def tu_sources(src, work, cfg, unpatched=()):
    """Write the TUs (patched unless named in unpatched) into WORK/tu/<set>/Source."""
    tag = "unpatched-" + "-".join(sorted(unpatched)) if unpatched else "patched"
    d = os.path.join(work, "tu", tag, "Source")
    os.makedirs(d, exist_ok=True)
    paths = {}
    for tu in cfg["tus"]:
        p = os.path.join(src, "libs-base", "Source", tu["file"])
        with open(p, "rb") as f:
            raw = f.read()
        if sha256(raw) != tu["upstream_sha256"]:
            raise SystemExit("upstream %s sha256 %s != pinned %s" % (tu["file"], sha256(raw), tu["upstream_sha256"]))
        text = raw.decode()
        if tu["file"] not in unpatched:
            with open(os.path.join(HERE, tu["patch"])) as f:
                text = apply_patch(f.read(), text)
        paths[tu["file"]] = os.path.join(d, tu["file"])
        with open(paths[tu["file"]], "w") as f:
            f.write(text)
    return paths


def compile_tu(cc, cmd, path, obj):
    if os.path.exists(obj):
        os.unlink(obj)
    r = subprocess.run([cc] + cmd + ["-ferror-limit=0", "-x", "objective-c", "-c", path, "-o", obj],
                       capture_output=True, text=True, timeout=600)
    errors = [l for l in r.stderr.splitlines() if ": error:" in l]
    ok = r.returncode == 0 and os.path.exists(obj)
    if ok:
        with open(obj, "rb") as f:
            if struct.unpack("<4I", f.read(16)) != MH:
                ok, errors = False, ["error: object is not a thin arm64 MH_OBJECT"]
    return ok, errors


def norm(s, roots):
    for path, tag in roots:
        s = s.replace(path, tag)
    return s


def cmd_run(gsc, src, work, out, results):
    src, work, out, results = [os.path.abspath(x) for x in (src, work, out, results)]
    cfg, gaps = load(LAYER), load(GAPS)
    env, cmd = base_cmd(gsc, src, work, out)
    roots = [(os.path.join(work, "tu"), "$TU"), (out, "$OUT"), (work, "$WORK"), (src, "$SRC")]
    controls = [{"id": "positive", "drop": None, "expect_fail": {}}]
    for g in gaps["gaps"]:
        controls.append({"id": "drop-" + g["id"], "drop": g["drop"], "expect_fail": g["drop"]["expect_fail"]})
    os.makedirs(os.path.join(work, "obj"), exist_ok=True)
    report, bad = {"v": 0, "clang": env.clang_version(), "target": env.TARGET, "controls": []}, []
    for c in controls:
        drop = c["drop"] or {}
        inc = make_variant(work, c["id"], drop)
        paths = tu_sources(src, work, cfg, tuple(drop.get("unpatch", ())))
        row = {"id": c["id"], "tus": {}}
        for tu in cfg["tus"]:
            f = tu["file"]
            obj = os.path.join(work, "obj", "%s-%s.o" % (c["id"], f))
            ok, errors = compile_tu(env.CC, layer_flags(inc) + cmd, paths[f], obj)
            first = norm(errors[0], roots) if errors else ""
            row["tus"][f] = {"result": "ok" if ok else "fail", "errors": len(errors), "first_error": first}
            want = c["expect_fail"].get(f)
            if want is None and not ok:
                bad.append("%s: %s should compile, got %s" % (c["id"], f, first))
            elif want is not None and ok:
                bad.append("%s: %s compiled without the fix (negative control did not fail)" % (c["id"], f))
            elif want is not None and not re.search(want, first):
                bad.append("%s: %s failed, but not with /%s/: %s" % (c["id"], f, want, first))
        report["controls"].append(row)
        print("%-14s %s" % (c["id"], "  ".join("%s %s" % (f, r["result"]) for f, r in row["tus"].items())))
    os.makedirs(results, exist_ok=True)
    with open(os.path.join(results, "controls.json"), "w") as f:
        json.dump(report, f, indent=1, sort_keys=True)
        f.write("\n")
    for b in bad:
        print("FAIL", b)
    return 1 if bad else 0


# ---- prototype audit: each cast in the patches must equal the selector's declaration

def abi_type(qt, desugared):
    t = (desugared or qt).strip()
    if t in ("id", "instancetype", "Class") or t.startswith("id<") or re.match(r"^[A-Z]\w*\s*(<.*>)?\s*\*$", t):
        return "id"
    return t


CAST = re.compile(r"\(\((\w+(?:\s+\w+)*(?:\s*\*+)?)\s*\(\*\)\(([^()]*)\)\)([\w>-]+)\)\([^,()]+,\s*(@selector\([^()]*\)|[\w]+)")


def casts(line):
    """(ret, params, imp variable, SEL argument) for each typed IMP call on a line."""
    return CAST.findall(line)


def unparsed(lines):
    """Added lines holding a function-pointer cast that casts() cannot read, so
    no cast escapes the count or the audit."""
    return [l.strip() for l in lines if l.count("(*)(") != len(casts(l))]


def parse_proto(ret, params, typedefs):
    fix = lambda t: typedefs.get(t.strip(), t.strip())
    return tuple([fix(ret)] + [fix(p) for p in params.split(",")])


def selector_of(tu, selarg):
    m = re.match(r"@selector\((.*)\)$", selarg)
    if m:
        return m.group(1), None
    if selarg in tu["sel_vars"]:
        return tu["sel_vars"][selarg], None
    if selarg in tu.get("dynamic", {}):
        return None, tu["dynamic"][selarg]
    return None, None


def method_decls(env, cmd, work, selectors):
    """{selector: set of (ret, id, SEL, *params)} from libs-base's headers, via clang's AST."""
    probe = os.path.join(work, "audit-probe.m")
    with open(probe, "w") as f:
        f.write("#import <Foundation/Foundation.h>\n")
    got = {}
    for sel in sorted(selectors):
        r = subprocess.run([env.CC] + cmd + ["-x", "objective-c", "-fsyntax-only", "-Xclang", "-ast-dump=json",
                            "-Xclang", "-ast-dump-filter=" + sel, probe], capture_output=True, text=True, timeout=600)
        if r.returncode != 0:
            raise SystemExit("audit probe failed:\n" + r.stderr[:2000])
        dec = json.JSONDecoder()
        s, i = r.stdout, 0
        while True:
            i = s.find("{", i)
            if i < 0:
                break
            node, i = dec.raw_decode(s, i)
            if node.get("kind") != "ObjCMethodDecl" or node.get("name") != sel:
                continue
            rt = node["returnType"]
            sig = [abi_type(rt["qualType"], rt.get("desugaredQualType")), "id", "SEL"]
            for p in node.get("inner", []):
                if p.get("kind") == "ParmVarDecl":
                    sig.append(abi_type(p["type"]["qualType"], p["type"].get("desugaredQualType")))
            got.setdefault(sel, set()).add(tuple(sig))
    return got


def audit_calls(cfg, bad):
    """[(tu, line, var, selector or None, dynamic rule or None, cast signature)];
    casts it cannot read, or a count that differs from layer.json, go to bad."""
    typedefs = cfg["audit"]["typedefs"]
    calls = []
    for tu in cfg["tus"]:
        with open(os.path.join(HERE, tu["patch"])) as f:
            lines = added_lines(f.read())
        for l in unparsed(lines):
            bad.append("%s: cast not understood: %s" % (tu["patch"], l))
        n = sum(len(casts(l)) for l in lines)
        if n != tu["casts"]:
            bad.append("%s: %d casts, layer.json says %d" % (tu["patch"], n, tu["casts"]))
        for line in lines:
            for ret, params, var, selarg in casts(line):
                sel, dyn = selector_of(tu, selarg)
                calls.append((tu["file"], line.strip(), var, sel, dyn, parse_proto(ret, params, typedefs), selarg))
    return calls


def cmd_audit(gsc, src, work, out):
    src, work, out = [os.path.abspath(x) for x in (src, work, out)]
    cfg = load(LAYER)
    env, cmd = base_cmd(gsc, src, work, out)
    inc = make_variant(work, "positive", None)
    cmd = layer_flags(inc) + cmd
    typedefs = cfg["audit"]["typedefs"]
    bad = []
    calls = audit_calls(cfg, bad)
    # every SEL variable the table names must be assigned only that selector upstream
    for tu in cfg["tus"]:
        with open(os.path.join(src, "libs-base", "Source", tu["file"])) as f:
            text = f.read()
        for var, sel in tu["sel_vars"].items():
            seen = set(re.findall(r"\b%s\s*=\s*@selector\(([^()]*)\)" % re.escape(var), text))
            if seen != {sel}:
                bad.append("%s: %s is assigned %s upstream, table says %s" % (tu["file"], var, sorted(seen), sel))
    decls = method_decls(env, cmd, work, {c[3] for c in calls if c[3]})
    for f, line, var, sel, dyn, have, selarg in calls:
        if sel:
            want = decls.get(sel, set())
            if len(want) != 1:
                bad.append("%s: %s has %d distinct declarations %s: %s" % (f, sel, len(want), sorted(want), line))
            elif have not in want:
                bad.append("%s: cast %s but %s is declared %s: %s" % (f, have, sel, sorted(want)[0], line))
        elif dyn:
            allowed = {parse_proto(r, p, typedefs) for r, p in dyn["allowed"]}
            if have not in allowed:
                bad.append("%s: cast %s, rule for %s allows %s: %s" % (f, have, selarg, sorted(allowed), line))
        else:
            bad.append("%s: SEL argument %s has no selector in layer.json: %s" % (f, selarg, line))
    print("audited %d casts: %d against header declarations, %d by rule" % (
        len(calls), sum(1 for c in calls if c[3]), sum(1 for c in calls if c[4])))
    for b in bad:
        print("FAIL", b)
    return 1 if bad or not calls else 0


# ---- offline consistency (CI, no sources needed)

def cmd_offline(results_dir=None):
    cfg, gaps = load(LAYER), load(GAPS)
    results_dir = results_dir or os.path.join(HERE, "results")
    bad = []
    with open(os.path.join(HERE, "include", PREFIX)) as f:
        header = f.read()
    ids = [g["id"] for g in gaps["gaps"]]
    if len(set(ids)) != len(ids):
        bad.append("duplicate gap ids")
    files = {t["file"] for t in cfg["tus"]}
    for g in gaps["gaps"]:
        for k in ("id", "tus", "symptom", "cause", "fix", "drop"):
            if not g.get(k):
                bad.append("%s: missing %s" % (g.get("id"), k))
        d = g.get("drop", {})
        if not d.get("expect_fail"):
            bad.append("%s: negative control names no failing TU" % g["id"])
        for tu in d.get("expect_fail", {}):
            if tu not in files:
                bad.append("%s: unknown TU %s" % (g["id"], tu))
        if d.get("strip_gap"):
            try:
                strip_gap(header, d["strip_gap"])
            except ValueError as e:
                bad.append(str(e))
        if d.get("omit_file") and not os.path.exists(os.path.join(HERE, d["omit_file"])):
            bad.append("%s: %s missing" % (g["id"], d["omit_file"]))
        for u in d.get("unpatch", []):
            if u not in files:
                bad.append("%s: unpatch names unknown TU %s" % (g["id"], u))
    for t in cfg["tus"]:
        with open(os.path.join(HERE, t["patch"])) as f:
            text = f.read()
        if not text.startswith("SPDX-License-Identifier: " + "LGPL-2.0-or-later\n"):
            bad.append("%s: patch must keep libs-base's LGPL (SPDX first line)" % t["patch"])
        try:
            old, new, hunks = parse_patch(text)
        except ValueError as e:
            bad.append("%s: %s" % (t["patch"], e))
            continue
        if old != "a/Source/" + t["file"] or new != "b/Source/" + t["file"]:
            bad.append("%s: patches %s, not Source/%s" % (t["patch"], old, t["file"]))
        n = sum(len(casts(l)) for l in added_lines(text))
        for l in unparsed(added_lines(text)):
            bad.append("%s: cast not understood: %s" % (t["patch"], l))
        if n != t["casts"]:
            bad.append("%s: %d casts, layer.json says %d" % (t["patch"], n, t["casts"]))
        for l in added_lines(text):
            for _, _, _, selarg in casts(l):
                if selector_of(t, selarg) == (None, None):
                    bad.append("%s: SEL argument %s has no selector" % (t["patch"], selarg))
    # committed results must show the expected outcome of every control
    p = os.path.join(results_dir, "controls.json")
    rep = load(p)
    rows = {r["id"]: r for r in rep["controls"]}
    want = ["positive"] + ["drop-" + i for i in ids]
    if sorted(rows) != sorted(want):
        bad.append("results: controls %s, expected %s" % (sorted(rows), sorted(want)))
    for cid in want:
        r = rows.get(cid, {"tus": {}})
        exp = {} if cid == "positive" else [g for g in gaps["gaps"] if "drop-" + g["id"] == cid][0]["drop"]["expect_fail"]
        for f in files:
            got = r["tus"].get(f)
            if got is None:
                bad.append("results: %s lacks %s" % (cid, f)); continue
            if f in exp:
                if got["result"] != "fail" or not re.search(exp[f], got["first_error"]):
                    bad.append("results: %s %s should fail with /%s/" % (cid, f, exp[f]))
            elif got["result"] != "ok" or got["errors"] or got["first_error"]:
                bad.append("results: %s %s should be ok" % (cid, f))
    for b in bad:
        print("FAIL", b)
    print("offline: %d gaps, %d TUs, %d controls, %s" % (len(ids), len(files), len(rows), "FAIL" if bad else "ok"))
    return 1 if bad else 0


def cmd_compare(committed, fresh):
    """Committed controls against a fresh run: identical bytes under the
    recorded clang; under another clang, the same result for every control and
    TU (first-error text and error counts may differ between clang versions)."""
    a_raw, b_raw = open(committed, "rb").read(), open(fresh, "rb").read()
    a, b = json.loads(a_raw), json.loads(b_raw)
    if a.get("clang") == b.get("clang"):
        if a_raw != b_raw:
            print("FAIL committed results differ from this run (same clang: %s)" % a.get("clang"))
            return 1
        print("compare: identical to committed results (%s)" % a.get("clang"))
        return 0
    def proj(r):
        return {(c["id"], tu): v["result"] for c in r["controls"] for tu, v in c["tus"].items()}
    pa, pb = proj(a), proj(b)
    bad = sorted(k for k in set(pa) | set(pb) if pa.get(k) != pb.get(k))
    for cid, tu in bad:
        print("FAIL %s %s: committed %s, this run %s" % (cid, tu, pa.get((cid, tu)), pb.get((cid, tu))))
    print("compare: %d results against committed (%s; this run %s), %s"
          % (len(pa), a.get("clang"), b.get("clang"), "FAIL" if bad else "ok"))
    return 1 if bad else 0


def main(argv):
    if argv[:1] == ["offline"]:
        return cmd_offline(argv[1] if len(argv) > 1 else None)
    if argv[:1] == ["run"] and len(argv) == 6:
        return cmd_run(*argv[1:])
    if argv[:1] == ["audit"] and len(argv) == 5:
        return cmd_audit(*argv[1:])
    if argv[:1] == ["compare"] and len(argv) == 3:
        return cmd_compare(*argv[1:])
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
