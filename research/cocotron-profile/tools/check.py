#!/usr/bin/env python3
"""N01-2-1 checker for the Tirol Cocotron profile header.

  check.py verify
      Offline. The header declares exactly the names in declarations.json,
      one `decl:` marker per line; each file N01-2 needs it for is listed with
      the names it uses; and results/report.json agrees with both and records
      baseline fail, positive ok and every negative failing with its error.
  check.py probe
      Offline, needs only clang (CC). For each declaration, compiles its
      `probe` line from declarations.json (used the way its upstream user
      uses it) with -fsyntax-only against the header: it must pass with the
      header and fail, naming the declaration, with that line removed.
  check.py full SRC N012 WORK [--all]
      SRC is N01-2's fetched tree (tools/fetch.sh), N012 its
      research/cocotron-appkit at the pinned commit. Compiles each needing
      file with N01-2's shim alone (baseline), with this header added
      (positive), and with this header minus one declaration at a time
      (negative: every user of it must fail with its error). --all also
      rebuilds all of AppKit and compares against N01-2's committed table.
      Writes WORK/report.json and requires it byte-equal to results/report.json.
"""
import json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DECLS = os.path.join(HERE, "declarations.json")
REPORT = os.path.join(HERE, "results", "report.json")
MARK = re.compile(r"/\* decl: (\S+) \*/")


def load(p):
    with open(p) as f:
        return json.load(f)


def header_path(d):
    return os.path.join(HERE, d["header"])


def markers(text):
    """name -> number of lines carrying its marker."""
    out = {}
    for line in text.splitlines():
        for m in MARK.findall(line):
            out[m] = out.get(m, 0) + 1
    return out


def without(text, name):
    tag = "/* decl: %s */" % name
    return "".join(l for l in text.splitlines(True) if tag not in l)


def verify(decls, header_text, report):
    errs = []
    names = [x["name"] for x in decls["declarations"]]
    mk = markers(header_text)
    for n in names:
        if mk.get(n, 0) != 1:
            errs.append("REJECT header: %s declared on %d lines, want 1" % (n, mk.get(n, 0)))
    for n in sorted(set(mk) - set(names)):
        errs.append("REJECT header: %s supplied but not listed in declarations.json" % n)
    for x in decls["declarations"]:
        if not x.get("facts"):
            errs.append("REJECT %s: no source fact" % x["name"])
        if not x.get("users"):
            errs.append("REJECT %s: no user file, so no negative control" % x["name"])
    want = {}
    for x in decls["declarations"]:
        for u in x["users"]:
            want.setdefault(u, []).append(x["name"])
    if {k: sorted(v) for k, v in want.items()} != {k: sorted(v) for k, v in decls["needs"].items()}:
        errs.append("REJECT needs: does not match the users of the declarations")
    if report is None:
        return errs + ["REJECT results/report.json: missing"]
    if report.get("declarations") != [{k: x[k] for k in ("name", "users", "facts")} for x in decls["declarations"]]:
        errs.append("REJECT report: declarations differ from declarations.json")
    for f in decls["needs"]:
        r = report.get("files", {}).get(f, {})
        if r.get("baseline") != "fail":
            errs.append("REJECT report: %s baseline %s, want fail (the header would fix nothing)" % (f, r.get("baseline")))
        if r.get("positive") != "ok":
            errs.append("REJECT report: %s positive %s, want ok" % (f, r.get("positive")))
    for x in decls["declarations"]:
        neg = report.get("negatives", {}).get(x["name"], {})
        for u in x["users"]:
            r = neg.get(u, {})
            if r.get("status") != "fail" or not r.get("error", "").startswith(x["negative_error"]):
                errs.append("REJECT report: without %s, %s gave %s %r, want fail %r"
                            % (x["name"], u, r.get("status"), r.get("error"), x["negative_error"]))
    full = report.get("full")
    if full is not None:
        if full.get("ok_to_fail"):
            errs.append("REJECT report: header breaks %s" % ", ".join(full["ok_to_fail"]))
        if sorted(full.get("fail_to_ok", [])) != sorted(decls["needs"]):
            errs.append("REJECT report: full rebuild fixed %s, want exactly %s"
                        % (full.get("fail_to_ok"), sorted(decls["needs"])))
    return errs


def read_tsv(p):
    rows = {}
    clang = ""
    with open(p) as f:
        for line in f:
            if line.startswith("# clang: "):
                clang = line[len("# clang: "):].split(";")[0]
                continue
            c = line.rstrip("\n").split("\t")
            if c[0] == "file" or len(c) < 4:
                continue
            rows[c[0]] = {"status": c[2], "error": c[3], "classes": c[4] if len(c) > 4 else "-"}
    return rows, clang


def measure(src, n012, work, tag, shim_text, only):
    os.makedirs(work, exist_ok=True)
    shim = os.path.join(work, "shim-%s.h" % tag)
    with open(shim, "w") as f:
        f.write(shim_text)
    out = os.path.join(work, "%s.tsv" % tag)
    cmd = [sys.executable, "-I", os.path.join(n012, "tools", "measure.py"), src, os.path.join(work, "w-" + tag), out, "--shim", shim]
    if only:
        cmd += ["--only", only]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)
    return read_tsv(out)


def full(src, n012, work, all_files):
    decls = load(DECLS)
    with open(os.path.join(n012, "shim", "tirol_appkit_shim.h")) as f:
        base = f.read()
    with open(header_path(decls)) as f:
        prof = f.read()
    only = "^(%s)$" % "|".join(re.escape(f) for f in sorted(decls["needs"]))
    b, clang = measure(src, n012, work, "baseline", base, only)
    p, _ = measure(src, n012, work, "positive", base + "\n" + prof, only)
    rep = {"v": 0, "clang": clang, "n01_2_commit": decls["n01_2"]["commit"],
           "declarations": [{k: x[k] for k in ("name", "users", "facts")} for x in decls["declarations"]],
           "files": {}, "negatives": {}}
    for f in sorted(decls["needs"]):
        rep["files"][f] = {"baseline": b[f]["status"], "baseline_error": b[f]["error"], "positive": p[f]["status"]}
        print("baseline %-38s %s %s" % (f, b[f]["status"], b[f]["error"]))
        print("positive %-38s %s" % (f, p[f]["status"]))
    for x in decls["declarations"]:
        n = x["name"]
        r, _ = measure(src, n012, work, "without-" + n, base + "\n" + without(prof, n),
                       "^(%s)$" % "|".join(re.escape(u) for u in x["users"]))
        rep["negatives"][n] = {u: {"status": r[u]["status"], "error": r[u]["error"]} for u in x["users"]}
        for u in x["users"]:
            print("negative without %s: %s %s %s" % (n, u, r[u]["status"], r[u]["error"]))
    if all_files:
        ref, _ = read_tsv(os.path.join(n012, "results", "build-files.tsv"))
        a, _ = measure(src, n012, work, "all", base + "\n" + prof, None)
        rep["full"] = {
            "compiled_before": sum(r["status"] == "ok" for r in ref.values()),
            "compiled_after": sum(r["status"] == "ok" for r in a.values()),
            "total": len(a),
            "fail_to_ok": sorted(f for f in a if ref.get(f, {}).get("status") == "fail" and a[f]["status"] == "ok"),
            "ok_to_fail": sorted(f for f in a if ref.get(f, {}).get("status") == "ok" and a[f]["status"] != "ok"),
            "new_classes": sorted(c for f in a if ref.get(f, {}).get("status") == "fail" and a[f]["status"] == "ok"
                                  for c in a[f]["classes"].split(",") if c != "-"),
        }
        print("full rebuild: %(compiled_before)d -> %(compiled_after)d / %(total)d; fixed %(fail_to_ok)s; broke %(ok_to_fail)s; new classes %(new_classes)s" % rep["full"])
    out = os.path.join(work, "report.json")
    with open(out, "w") as f:
        json.dump(rep, f, indent=1, sort_keys=True)
        f.write("\n")
    errs = verify(decls, prof, rep)
    if all_files and os.path.exists(REPORT):
        with open(out, "rb") as a, open(REPORT, "rb") as c:
            if a.read() != c.read():
                errs.append("REJECT results/report.json: differs from this run (%s)" % out)
    return errs


PROBE_TARGET = "arm64-apple-macosx11"


def compile_probe(cc, header_text, probe, work, tag):
    """Syntax-check one probe: `@class NSString;`, the header text, the probe."""
    p = os.path.join(work, "probe-%s.m" % tag)
    with open(p, "w") as f:
        f.write("@class NSString;\n" + header_text + "\n" + probe + "\n")
    r = subprocess.run([cc, "-target", PROBE_TARGET, "-nostdinc", "-fsyntax-only", "-Werror=incompatible-pointer-types", "-x", "objective-c", p],
                       capture_output=True, text=True)
    return r.returncode == 0, r.stderr


def probe(cc=None):
    import tempfile
    cc = cc or os.environ.get("CC", "clang")
    decls = load(DECLS)
    with open(header_path(decls)) as f:
        text = f.read()
    errs = []
    with tempfile.TemporaryDirectory() as work:
        for x in decls["declarations"]:
            n = x["name"]
            if not x.get("probe"):
                errs.append("REJECT %s: no probe" % n)
                continue
            ok, err = compile_probe(cc, text, x["probe"], work, n)
            print("probe %s with header: %s" % (n, "ok" if ok else "fail"))
            if not ok:
                errs.append("REJECT probe %s: does not compile with the header: %s" % (n, err.strip()[:300]))
            ok, err = compile_probe(cc, without(text, n), x["probe"], work, n + "-without")
            named = "'%s'" % n in err
            print("probe %s without its line: %s%s" % (n, "ok" if ok else "fail", " (names it)" if named else ""))
            if ok or not named:
                errs.append("REJECT probe %s: removing its line does not fail the probe naming it" % n)
    return errs


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "verify"
    if cmd == "verify":
        decls = load(DECLS)
        with open(header_path(decls)) as f:
            text = f.read()
        errs = verify(decls, text, load(REPORT) if os.path.exists(REPORT) else None)
    elif cmd == "probe":
        errs = probe()
    elif cmd == "full":
        errs = full(sys.argv[2], sys.argv[3], sys.argv[4], "--all" in sys.argv[5:])
    else:
        sys.exit(__doc__)
    for e in errs:
        print(e)
    print("%s: %s" % (cmd, "FAIL" if errs else "ok"))
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
