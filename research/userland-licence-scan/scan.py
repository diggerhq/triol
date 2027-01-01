#!/usr/bin/env python3
"""Per-file licence scan of every userland fork I04 chose (ticket I04-1).

Runs I01's import scan (policy/imports/imports.py scan_tree: SPDX tag, header
fingerprint, nearest LICENSE/COPYING; deny scan) over each fork in forks.json,
writes one per-file report per fork, derives each dylib's licence label from
the files compiled into it, and checks a label map against the reports.

  scan.py scan SRC [--out DIR]     scan the forks under a Darling checkout (fetch.sh)
  scan.py labels                   reports -> labels.json (reconciled label per dylib)
  scan.py check [--map FILE]       label map vs reports; named errors (default: every
                                   map in research/userland-choice, else the I04 snapshot)
  scan.py verify SRC               rescan SRC, fail on any change from the committed reports

Exit 0 pass, 1 fail. Standard-library Python 3.10+. Engineering control, not legal advice.
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(REPO, "policy", "imports"))
import imports as i01  # noqa: E402  (I01 import scan, reused as is)

TOOL = "research/userland-licence-scan/scan.py v0 over policy/imports/imports.py scan_tree"
I04_DIR = os.path.join(REPO, "research", "userland-choice")
UNKNOWN = "NOASSERTION"

# I01's fingerprints are tried in order and the AGPL rows come first. The full
# GPL-3.0 text names the "GNU Affero General Public License" (section 13) and
# says "either version 3 of the License, or" (how to apply), so a GPL-3.0
# LICENSE file scans as AGPL-3.0-or-later; the MPL-2.0 text names the AGPL
# "Version 3.0" among its secondary licences, so it scans as AGPL-3.0-only.
# I01's rules.json is not ours to edit. We put, ahead of all rows, a sentence
# found only in each full licence text (never in a header grant), and the MPL
# row, and report the defect (README "I01 defect"). Rows are data, not code.
TEXT_FIRST = [
    {"id": "GPL-3.0-only", "all": [
        "the gnu general public license is a free, copyleft license for software and other kinds of works"]},
    {"id": "LGPL-3.0-only", "all": [
        "this version of the gnu lesser general public license incorporates the terms and conditions of version 3 of the gnu general public license"]},
]


def rules(stock=False):
    r = i01.load_rules()
    if stock:
        return r
    fps = r["fingerprints"]
    mpl = [f for f in fps if f["id"] == "MPL-2.0"]
    r["fingerprints"] = TEXT_FIRST + mpl + [f for f in fps if f["id"] != "MPL-2.0"]
    return r


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def forks():
    return load(os.path.join(HERE, "forks.json"))


def compiled_paths():
    """Darling-relative source paths compiled into in-scope dylibs (I04), merged path first."""
    merged = os.path.join(I04_DIR, "inputs", "darling-source-licences.json")
    if os.path.exists(merged):
        return sorted(p for p in load(merged)["files"] if not p.startswith("build/"))
    return load(os.path.join(HERE, "inputs", "compiled-paths.json"))["paths"]


def split(expr):
    """SPDX ids an expression names; 'A AND B' -> {A, B}, 'A OR B' kept whole."""
    return {p.strip() for p in expr.split(" AND ") if p.strip()}


def label_of(counts):
    """AND of each licence by file count, most files first; unknowns are not a licence."""
    ids = collections.Counter()
    for expr, n in counts.items():
        if expr != UNKNOWN:
            for i in split(expr):
                ids[i] += n
    return " AND ".join(i for i, _ in sorted(ids.items(), key=lambda kv: (-kv[1], kv[0])))


# ---------------------------------------------------------------- scan

def scan_fork(src, fork, comp, r, pol):
    if fork["kind"] == "tirol":
        root = os.path.join(REPO, fork["path"])
        files = [f for f in i01.walk(root) if "__pycache__" not in f and not f.endswith(".pyc")]
        prefix, extra = "", []
    elif fork["kind"] == "submodule":
        root, prefix = os.path.join(src, fork["path"]), fork["path"] + "/"
        nested = [f["path"][len(prefix):] + "/" for f in forks()["forks"]
                  if f["path"].startswith(prefix)]  # a fork inside this one is its own report
        files, extra = [f for f in i01.walk(root) if not f.startswith(tuple(nested))], []
    else:
        # A directory of Darling itself: Darling's own licence files above it govern
        # files that carry no licence of their own, as they would in an import.
        root, prefix = src, fork["path"] + "/"
        files = [fork["path"] + "/" + f for f in i01.walk(os.path.join(src, fork["path"]))]
        parts = fork["path"].split("/")
        extra = [f for d in ["/".join(parts[:k]) for k in range(len(parts))]
                 for f in sorted(os.listdir(os.path.join(src, d) if d else src))
                 if i01.is_license_file(f, r) and os.path.isfile(os.path.join(src, d, f))
                 for f in [(d + "/" + f) if d else f]]
        files = extra + files
    if fork["fork"] == "swift-corelibs-foundation":
        # Keep the Runtime Library Exception that I04 measured on this pin.
        fp = {"id": "Apache-2.0 WITH Swift-exception",
              "all": ["apache license", "version 2.0", "runtime library exception"]}
        r = dict(r, fingerprints=[fp] + r["fingerprints"])
    s = i01.scan_tree(root, files, r, pol)
    stock = i01.scan_tree(root, files, rules(stock=True), pol)
    lic = s["licenses"]
    if fork["kind"] == "tirol":
        # Original Tirol code carries no per-file header; its A11 sidecar is the grant.
        recs = load(os.path.join(root, "PROVENANCE.json"))["records"]
        for rel, v in lic.items():
            for rec in recs:
                if v["license"] == UNKNOWN and i01.matches(rec["paths"], rel):
                    v.update(license=rec["license"], evidence="a11: " + rec["id"])
    digests = {rel: i01.sha256(i01.read(root, rel)) for rel in files}
    own = [f for f in files if f not in extra]
    rel_of = {f: (f[len(prefix):] if prefix and f.startswith(prefix) else f) for f in own}
    if fork["kind"] == "tirol":
        cset = set(own)
    else:
        cset = {f for f in own if (f if fork["kind"] == "darling-tree" else prefix + f) in comp}
    out = {
        "v": 0, "tool": TOOL, "fork": fork["fork"], "path": fork["path"], "kind": fork["kind"],
        "url": fork["url"], "revision": fork["revision"], "dylibs": fork["dylibs"],
        "tree_sha256": i01.tree_digest({rel_of[f]: digests[f] for f in own}),
        "stock_counts": dict(sorted(collections.Counter(
            stock["licenses"][f]["license"] for f in own).items())),
        "stock_differences": {rel_of[f]: [v["license"], v["evidence"]]
                              for f in own for v in [stock["licenses"][f]] if v != lic[f]},
        "governing": {f: lic[f]["license"] for f in extra},
        "files": {rel_of[f]: [lic[f]["license"], lic[f]["evidence"]] for f in own},
        "compiled": sorted(rel_of[f] for f in cset),
        "deny": [dict(h, file=rel_of.get(h["file"], h["file"])) for h in s["deny"]],
    }
    out["tree_counts"] = dict(sorted(collections.Counter(v[0] for v in out["files"].values()).items()))
    out["compiled_counts"] = dict(sorted(collections.Counter(
        out["files"][f][0] for f in out["compiled"]).items()))
    return out


def cmd_scan(src, out_dir, name=None):
    r, pol = rules(), i01.a11.load_policy()
    comp = set(compiled_paths())
    os.makedirs(out_dir, exist_ok=True)
    seen = set()
    for fork in forks()["forks"]:
        if name and fork["fork"] != name:
            continue
        rep = scan_fork(src, fork, comp, r, pol)
        if not rep["files"]:
            raise SystemExit("Empty fork: " + fork["fork"])
        seen.update(fork["path"] + "/" + f for f in rep["compiled"])
        with open(os.path.join(out_dir, fork["fork"] + ".json"), "w", encoding="utf-8") as f:
            json.dump(rep, f, indent=0, sort_keys=True)
            f.write("\n")
        print("%-24s %5d files  %4d compiled  %s" % (fork["fork"], len(rep["files"]),
              len(rep["compiled"]), label_of(rep["compiled_counts"]) or "-"))
    if name:
        return 0
    skip = tuple(n["path"] + "/" for n in forks().get("not_forks", []))
    missing = sorted(p for p in comp - seen if not p.startswith(skip))
    if missing:  # compiled files of a library outside every fork: report, don't drop
        print("FAIL COMPILED_OUTSIDE_FORKS (%d): %s" % (len(missing), ", ".join(missing[:8])))
    return 1 if missing else 0


# ---------------------------------------------------------------- labels

def reports(rdir=None):
    rdir = rdir or os.path.join(HERE, "reports")
    return {f["fork"]: load(os.path.join(rdir, f["fork"] + ".json")) for f in forks()["forks"]}


def klass(ids, r):
    rank = ["permissive", "weak-file", "weak-library", "strong"]
    best = "permissive"
    for i in ids:
        for k, prefixes in r["copyleft"].items():
            if any(i.startswith(p) or (" WITH " not in i and i.split(" OR ")[0].startswith(p))
                   for p in prefixes) and rank.index(k) > rank.index(best):
                best = k
    return best


def conflicts(ids, r):
    out = []
    for c in r["incompatible"]:
        a = sorted(i for i in ids if i.startswith(c["a"]))
        b = sorted(i for i in ids if i.startswith(c["b"]))
        if a and b:
            out.append("%s with %s: %s" % ("/".join(a), "/".join(b), c["why"]))
    return out


def library_files(rep, lib):
    # The two multi-target forks each list the smaller target explicitly
    # in <directory>/CMakeLists.txt, separate from the root library.
    targets = {"libc": ("libdarwin/", "libsystem_darwin.dylib"),
               "libsystem": ("containermanager/", "libsystem_containermanager.dylib")}
    if rep["fork"] not in targets:
        return rep["compiled"]
    prefix, target = targets[rep["fork"]]
    return [p for p in rep["compiled"] if p.startswith(prefix) == (os.path.basename(lib) == target)]


def build_labels(reps):
    r = rules()
    per_lib = collections.defaultdict(list)
    for name, rep in sorted(reps.items()):
        for lib in rep["dylibs"]:
            per_lib[lib].append(rep)
    lmap = {}
    for lib, rs in sorted(per_lib.items()):
        cc = collections.Counter()
        unknown, gpl, deny = [], [], []
        for rep in rs:
            cset = set(library_files(rep, lib))
            deny += ["%s/%s: %s" % (rep["path"], d["file"], d["code"]) for d in rep["deny"]
                     if d["file"] in cset]
            for f in sorted(cset):
                lic = rep["files"][f][0]
                cc[lic] += 1
                if lic == UNKNOWN:
                    unknown.append(rep["path"] + "/" + f)
                elif any(i.startswith(("GPL-", "AGPL-")) for i in split(lic)):
                    gpl.append(rep["path"] + "/" + f)
        lab = label_of(cc)
        ids = set(lab.split(" AND ")) if lab else set()
        lmap[lib] = {
            "base": " + ".join("%s@%s" % (x["path"], (x["revision"] or "main")[:12]) for x in rs),
            "fork": " + ".join(x["fork"] for x in rs), "licence": lab or UNKNOWN,
            "licence_class": klass(ids, r) if ids else "unknown", "compiled_files": sum(cc.values()),
            "files_by_licence": dict(sorted(cc.items())),
            "tree_files": sum(len(x["files"]) for x in rs), "unknown_compiled": sorted(unknown),
            "gpl_compiled": sorted(gpl), "deny_compiled": sorted(deny),
            "conflicts": conflicts(ids, r),
        }
    return {"v": 0, "tool": TOOL,
            "note": "Reconciled per-dylib licence label: the AND of every licence I01's scan "
                    "finds on the fork files compiled into the dylib (I04's compiled list), most "
                    "files first. NOASSERTION files are listed in unknown_compiled, not in the "
                    "label; gpl_compiled lists GPL/AGPL files; deny_compiled lists compiled files I01's "
                    "deny scan flags. conflicts applies I01's rules.json "
                    "incompatible pairs. Generated by scan.py labels from reports/.",
            "map": lmap}


def cmd_labels():
    with open(os.path.join(HERE, "labels.json"), "w", encoding="utf-8") as f:
        json.dump(build_labels(reports()), f, indent=1, sort_keys=True)
        f.write("\n")
    return 0


# ---------------------------------------------------------------- check

def check_map(lmap, reps):
    """Named errors: every dylib built from a fork has a label naming exactly its licences."""
    errs = []
    want = build_labels(reps)["map"]
    for lib, w in sorted(want.items()):
        got = lmap.get(lib)
        name = "%s (%s)" % (lib.rsplit("/", 1)[-1], w["fork"])
        if got is None:
            errs.append("LABEL_MISSING %s: no label; scan says %s" % (name, w["licence"]))
            continue
        g, s = split(got["licence"]), split(w["licence"])
        if g != s:
            extra, miss = sorted(g - s), sorted(s - g)
            why = []
            if miss:
                why.append("omits %s (%s)" % (", ".join(miss), ", ".join(
                    "%d files" % sum(n for e, n in w["files_by_licence"].items() if m in split(e))
                    for m in miss)))
            if extra:
                why.append("names %s, found on no compiled file" % ", ".join(extra))
            errs.append("LABEL_MISMATCH %s: label %r %s" % (name, got["licence"], "; ".join(why)))
    return errs


def i04_maps():
    merged = os.path.join(I04_DIR, "license-map.json")
    if os.path.exists(merged):
        return [("research/userland-choice/license-map.json", load(merged))]
    return [("inputs/i04-license-map.json (I04 snapshot)",
             load(os.path.join(HERE, "inputs", "i04-license-map.json")))]


def cmd_check(map_path):
    reps = reports()
    maps = [(map_path, load(map_path))] if map_path else i04_maps()
    bad = 0
    for name, m in maps:
        errs = check_map(m["map"], reps)
        for e in errs:
            print("FAIL " + e)
        print("%s: %s (%d labels checked, %d disagree)" % (
            name, "PASS" if not errs else "FAIL", len(build_labels(reps)["map"]), len(errs)))
        bad += bool(errs)
    return 1 if bad else 0


def cmd_verify(src):
    import tempfile
    with tempfile.TemporaryDirectory() as t:
        rc = cmd_scan(src, t)
        old = reports()
        diffs = [f["fork"] for f in forks()["forks"]
                 if load(os.path.join(t, f["fork"] + ".json")) != old.get(f["fork"])]
    for d in diffs:
        print("FAIL REPORT_CHANGED %s: rescan differs from reports/%s.json" % (d, d))
    print("verify:", "PASS" if not (diffs or rc) else "FAIL")
    return 1 if (diffs or rc) else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("scan"); p.add_argument("src"); p.add_argument("--out", default=os.path.join(HERE, "reports"))
    p.add_argument("--fork", choices=[f["fork"] for f in forks()["forks"]])
    sub.add_parser("labels")
    p = sub.add_parser("check"); p.add_argument("--map")
    p = sub.add_parser("verify"); p.add_argument("src")
    a = ap.parse_args(argv)
    if a.cmd == "scan":
        return cmd_scan(a.src, a.out, a.fork)
    if a.cmd == "labels":
        return cmd_labels()
    if a.cmd == "check":
        return cmd_check(a.map)
    return cmd_verify(a.src)


if __name__ == "__main__":
    sys.exit(main())
