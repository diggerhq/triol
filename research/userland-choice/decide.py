#!/usr/bin/env python3
"""I04: choose a userland base per library from I02, I03, E04 and C01 numbers.

Original code (Apache-2.0). Standard library only. Offline: every number comes
from committed inputs, so the decision regenerates byte for byte.

Inputs
  scope.json                               libraries in scope (hand-written)
  inputs/darling-measure.json              measure.py darling on an I02 artifact
  inputs/tirol-measure.json                measure.py tirol on Tirol's own dylibs
  research/darling-userland/table.json     I02 table (arm64 status, licence)
  research/apple-oss-userland/sweep-table.json, or until I03 merges
  inputs/i03-sweep-table.json              I03 sweep table (snapshot, sha256 recorded)
  research/v2-demand/matrix.tsv            E04 demand
  fixtures/native/evidence/facts.json      C01 probe binds

usage:
  decide.py write     regenerate decision.json, license-map.json, DECISION.md
  decide.py check     regenerate in memory; REJECT on any difference (exit 1)
"""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"
I03_MERGED = "research/apple-oss-userland/sweep-table.json"
I03_SNAPSHOT = "research/userland-choice/inputs/i03-sweep-table.json"
# Top-level licence file named by I03 sweep.json for each release (read in the
# I03 artifact by verify.py). None: the release ships no top-level licence file.
APPLE_LICENCE = {
    "Libc": "APSL-2.0", "objc4": "APSL-2.0", "dyld": "APSL-2.0", "Libsystem": "APSL-2.0",
    "CF": "APSL-2.0", "configd": "APSL-2.0", "libplatform": "Apache-2.0",
    "libpthread": "per-file, no top-level licence", "libmalloc": "per-file, no top-level licence",
    "launchd": "per-file, no top-level licence",
}
def licence_class(spdx):
    """Strongest copyleft in an SPDX expression: strong > weak > permissive; unknown if unasserted."""
    parts = spdx.replace(" WITH ", " ").split(" AND ")
    if any(p.startswith(("AGPL-", "GPL-")) for p in parts):
        return "strong"
    if any(p.startswith(("LGPL-", "MPL-", "APSL-")) for p in parts):
        return "weak"
    if any(p in ("NOASSERTION", "UNREADABLE") for p in parts):
        return "unknown"
    return "permissive"


def per_file_licence(counts):
    """Licence of a library from its compiled files: each distinct licence, most files first."""
    ids = set()
    for expr in counts:
        ids.update(expr.split(" AND "))
    lic = " AND ".join(sorted(ids, key=lambda i: (-sum(n for e, n in counts.items() if i in e.split(" AND ")), i)))
    rank = {"strong": 3, "weak": 2, "unknown": 1, "permissive": 0}
    return lic, max((licence_class(e) for e in counts), key=rank.get, default="unknown")


CF = "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
CF_LABEL = "APSL-2.0 AND GPL-3.0-or-later"
# R03 PR #253, copyleft_to_review["GPL-3.0-or-later"], relative to Darling CF.
# https://github.com/diggerhq/triol/blob/df9f05c082558e9276fcea33d299b2d5c9d71de4/frameworks/CoreFoundation/LICENSE-MAP.json
CF_GPL = (
    "CFAppVersionCheck.c",
    "CFDistributedNotification.c",
    "CFDistributedNotificationInternal.h",
    "CFFileDescriptor.c",
    "CFPasteboard.c",
    "CFPasteboardMach.c",
    "CFPasteboardMach.h",
    "CFPasteboardProtocol.h",
    "CFPasteboardService.c",
    "CFPasteboardStore.c",
    "CFPasteboardStore.h",
    "CFStringLocalizedFormat.h",
    "CFStringLocalizedFormat.m",
    "CFURLResourceKeys.c",
    "CFXPCBridge.c",
    "FoundationExceptions.m",
    "NSForwarding.m",
    "include/CoreFoundation/CFDistributedNotification_Private.h",
    "include/CoreFoundation/CFPasteboard_Private.h",
    "include/CoreFoundation/FoundationExceptions.h",
    "tests/cfrunloop-is-current.m",
    "tests/nsblockinvocation-forwarding-layout.m",
    "tests/nsdatecomponents-equality.m",
    "tests/nsdatecomponents-validity.m",
    "tests/nsdatecomponents-value-for-component.m",
)
CF_PREFIX = "src/external/corefoundation/"
OUTPUTS = ("decision.json", "license-map.json", "DECISION.md", "cf-gpl-files.txt")


def rel(p):
    return os.path.join(REPO, p)


def load(p):
    with open(rel(p)) as f:
        return json.load(f)


def sha256_file(p):
    with open(rel(p), "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def inputs(over=None):
    """All inputs as plain data. `over` replaces any of them (tests)."""
    i03_path = I03_MERGED if os.path.exists(rel(I03_MERGED)) else I03_SNAPSHOT
    demand = {}
    with open(rel("research/v2-demand/matrix.tsv")) as f:
        head = f.readline().rstrip("\n").split("\t")
        for line in f:
            r = dict(zip(head, line.rstrip("\n").split("\t")))
            demand.setdefault(r["lib"], {})[r["symbol"]] = set(r["app_ids"].split(","))
    d = {
        "scope": load("research/userland-choice/scope.json"),
        "darling": load("research/userland-choice/inputs/darling-measure.json"),
        "darling_files": load("research/userland-choice/inputs/darling-source-licences.json")["files"],
        "tirol": load("research/userland-choice/inputs/tirol-measure.json"),
        "i02": load("research/darling-userland/table.json"),
        "i03": load(i03_path),
        "demand": demand,
        "c01": sorted(b["symbol"] for b in load("fixtures/native/evidence/facts.json")["binds"]),
        "sources": {p: sha256_file(p) for p in (
            "research/userland-choice/scope.json",
            "research/userland-choice/inputs/darling-measure.json",
            "research/userland-choice/inputs/darling-source-licences.json",
            "research/userland-choice/inputs/tirol-measure.json",
            "research/darling-userland/table.json", i03_path,
            "research/v2-demand/matrix.tsv", "fixtures/native/evidence/facts.json")},
    }
    scan = "research/userland-licence-scan/labels.json"
    d["scanned"] = load(scan)["map"]
    d["sources"][scan] = sha256_file(scan)
    d.update(over or {})
    return d


def stats(names, table):
    apps = set()
    for n in names:
        apps |= table[n]
    return {"symbols": len(names), "apps": len(apps), "bind_cells": sum(len(table[n]) for n in names)}


def i02_row(i02, lib, image):
    for r in i02["rows"]:
        if r.get("install_name") == lib and r["image"] == image:
            return r
    return None


def decide(d):
    libs = [e["lib"] for e in d["scope"]["libraries"]]
    dm, tm = d["darling"]["rows"], d["tirol"]["rows"]
    i03 = {r["name"]: r for r in d["i03"]["rows"]}
    sysd = d["demand"].get(LIBSYSTEM, {})
    c01 = set(d["c01"])
    sub = [l for l in libs if l.startswith("/usr/lib/system/")]

    # Attribute libSystem demand to sub-libraries by what Darling's sub-library exports.
    attributed = {}
    for l in sub:
        attributed[l] = set(dm.get(l, {}).get("exports_demanded", [])) & (set(sysd) | c01)
    all_sub = set().union(*attributed.values()) if attributed else set()

    rows, lmap = [], {}
    for ent in d["scope"]["libraries"]:
        lib = ent["lib"]
        if lib in attributed:
            want = attributed[lib]
        elif lib == LIBSYSTEM:
            want = set(sysd) | c01
        else:
            want = set(d["demand"].get(lib, {}))
        want_sys = {n for n in want if n in sysd}
        table = sysd if (lib in attributed or lib == LIBSYSTEM) else d["demand"].get(lib, {})
        row = {"lib": lib, "tickets": ent["tickets"],
               "demand": stats(sorted(n for n in want if n in table), table),
               "c01_binds": len(want & c01)}

        # Darling candidate.
        m = dm.get(lib, {})
        dar = {"available": False}
        if m.get("image"):
            t = i02_row(d["i02"], lib, m["image"])
            have = set(m["exports_demanded"])
            if lib == LIBSYSTEM:  # umbrella: its own exports plus every re-exported sub-library
                have |= all_sub
            dar = {
                "available": bool(t and t["arm64"] == "builds") and not ent.get("host_bridge"),
                "arm64": t["arm64"] if t else "missing",
                "image": m["image"], "exports": m["exports"],
                "provides": len(want & have), "c01_provides": len(want & have & c01),
                "units": m["units"], "source": m["source"], "source_commit": m["source_commit"],
                "source_commit_date": m["source_commit_date"],
                "licence": t["license"] if t else None, "licence_class": t["license_class"] if t else None,
                "host_bridge": bool(ent.get("host_bridge")),
                "loads_on_tirol": t["loads_on_tirol"] if t else None,
            }
        # Apple candidate (I03).
        app = {"available": False, "release": None}
        if ent["apple"]:
            r = i03[ent["apple"]]
            linked = r["link"]["status"] == "linked"
            app = {
                "available": linked, "release": r["tag"], "commit": r["commit"],
                "units": r["units"], "compiled": r["compiled"], "failed": r["failed"],
                "link": r["link"]["status"],
                "top_cause": max(r["first_cause"].items(), key=lambda kv: (kv[1], kv[0]))[0] if r["first_cause"] else None,
                "provides": 0,  # no dylib: nothing is exported
                "licence": APPLE_LICENCE[ent["apple"]],
                "scan_excluded": r["scan_excluded"],
                "loads_on_tirol": r["loads_on_tirol"],
            }
        # Original Tirol code already on main.
        tir = {"available": False, "path": ent["tirol"]}
        if ent["tirol"] and lib in tm:
            have = set(tm[lib]["exports_demanded"])
            tir = {"available": True, "path": ent["tirol"], "exports": tm[lib]["exports"],
                   "provides": len(want & have), "c01_provides": len(want & have & c01),
                   "licence": "Apache-2.0"}
        if dar.get("arm64") and lib in d.get("scanned", {}) and not ent.get("host_bridge"):
            label = d["scanned"][lib]
            if lib != CF:
                dar["i02_licence"] = dar["licence"]
            dar["licence"] = CF_LABEL if lib == CF else label["licence"]
            if lib == CF:
                dar["compiled_licence"] = label["licence"]
            dar["licence_class"] = licence_class(dar["licence"])
            dar["licence_files"] = label["files_by_licence"]
        row.update(darling=dar, apple=app, tirol=tir)

        # Rule: the available candidate that provides the most demanded names.
        # Ties go to the Apple release (upstream, no fork to carry), then to Tirol
        # code already on main, then to Darling. No candidate: original Tirol code.
        order = [("apple", app), ("tirol", tir), ("darling", dar)]
        cands = [(c["provides"], -k, name) for k, (name, c) in enumerate(order) if c["available"]]
        if cands:
            choice = max(cands)[2]
        else:
            choice = "original"
        row["choice"] = choice
        if choice == "darling":
            base = "Darling fork %s@%s" % (dar["source"], (dar["source_commit"] or "")[:12])
            lic, cls = dar["licence"], dar["licence_class"]
            files = dar.get("licence_files")
        elif choice == "apple":
            base, lic, cls = "Apple release %s" % app["release"], app["licence"], "weak"
        elif choice == "tirol":
            base, lic, cls = "Tirol %s" % tir["path"], "Apache-2.0", "permissive"
        else:
            base, lic, cls = "original Tirol code (to write, %s)" % (", ".join(ent["tickets"]) or "no ticket"), "Apache-2.0", "permissive"
        if choice != "darling":
            files = None
        chosen = {"apple": app, "tirol": tir, "darling": dar}.get(choice, {"provides": 0})
        row.update(base=base, licence=lic, licence_class=cls,
                   gap=row["demand"]["symbols"] - chosen["provides"] if choice != "original" else row["demand"]["symbols"])
        if lib == LIBSYSTEM:
            row["unattributed"] = sorted(n for n in want if n not in all_sub)
        rows.append(row)
        lmap[lib] = {"base": base, "licence": lic, "licence_class": cls}
        if files is not None:
            if lib == CF:
                lmap[lib]["compiled_licence"] = dar["compiled_licence"]
            lmap[lib]["files_by_licence"] = files

    dec = {"v": 0, "rule": "per library, the available candidate providing the most demanded names; ties Apple > Tirol > Darling; none available: original Tirol code",
           "sources": d["sources"], "darling_rev": d["darling"]["darling_rev"],
           "c01_binds": len(c01), "libsystem_demand": len(sysd), "rows": rows}
    lic = {"v": 0, "note": "Per-dylib licence of the chosen base, for the coordinator. CoreFoundation uses the I04 fork label. cf-gpl-files.txt lists all 25 GPL paths from R03 PR #253. compiled_licence and files_by_licence describe only the compiled sources (inputs/darling-source-licences.json). See research/userland-licence-scan/labels.json for I04-1 scan limitations and conflicts.", "map": lmap}
    return dec, lic


def md(dec):
    out = ["# I04 decision (generated by decide.py, do not edit)", "",
           "Darling `%s`; libSystem demand %d names over 34 apps (E04); C01 probe binds %d." % (
               dec["darling_rev"][:12], dec["libsystem_demand"], dec["c01_binds"]), "",
           "Rule: " + dec["rule"] + ".", "",
           "| Library | Demand (names / apps / cells) | C01 | Darling: provides, units, licence | Apple (I03): compiled/units, link | Tirol: provides | Choice | Gap |",
           "|---|---|---|---|---|---|---|---|"]
    for r in dec["rows"]:
        d, a, t = r["darling"], r["apple"], r["tirol"]
        ds = "-" if "provides" not in d else "%d, %d, %s%s" % (d["provides"], d["units"], d["licence"], " (host bridge)" if d["host_bridge"] else "")
        as_ = "-" if not a["release"] else "%d/%d, %s" % (a["compiled"], a["units"], a["link"])
        ts = "-" if not t["available"] else str(t["provides"])
        name = r["lib"].rsplit("/", 1)[-1]
        out.append("| `%s` | %d / %d / %d | %d | %s | %s | %s | **%s** | %d |" % (
            name, r["demand"]["symbols"], r["demand"]["apps"], r["demand"]["bind_cells"], r["c01_binds"],
            ds, as_, ts, r["choice"], r["gap"]))
    u = [r for r in dec["rows"] if r["lib"] == LIBSYSTEM][0]["unattributed"]
    out += ["", "libSystem names no Darling sub-library exports (%d): %s" % (len(u), ", ".join("`%s`" % n for n in u) or "none"), ""]
    return "\n".join(out)


def render(d):
    dec, lic = decide(d)
    return {
        "decision.json": json.dumps(dec, indent=1, sort_keys=True) + "\n",
        "license-map.json": json.dumps(lic, indent=1, sort_keys=True) + "\n",
        "DECISION.md": md(dec),
        "cf-gpl-files.txt": "".join(p + "\n" for p in CF_GPL),
    }


def check_cf_licence(files_in, files):
    """Check the fork label and reconcile compiled sources with R03's full list."""
    bad = []
    cf = json.loads(files["license-map.json"])["map"].get(CF, {})
    if cf.get("licence") != CF_LABEL:
        bad.append("REJECT CF licence: label %r expected %r" % (cf.get("licence"), CF_LABEL))
    compiled = set(cf.get("compiled_licence", "").split(" AND "))
    listed = (files["cf-gpl-files.txt"] or "").splitlines()
    if listed != list(CF_GPL) or len(set(listed)) != 25:
        bad.append("REJECT CF GPL files: expected the 25 paths from R03 #253")
    for p, v in files_in.items():
        if not p.startswith(CF_PREFIX):
            continue
        ids = set(v["licence"].split(" AND "))
        if ids - compiled:
            bad.append("REJECT CF licence: compiled label omits %s" % sorted(ids - compiled))
        if p[len(CF_PREFIX):] in listed:
            if "GPL-3.0-or-later" not in ids:
                bad.append("REJECT CF GPL files: %s is listed but labelled %s" % (p, v["licence"]))
        elif "GPL-3.0-or-later" in ids:
            bad.append("REJECT CF GPL files: missing %s" % p)
    return bad


def committed():
    out = {}
    for name in OUTPUTS:
        p = os.path.join(HERE, name)
        if os.path.exists(p):
            with open(p) as f:
                out[name] = f.read()
        else:
            out[name] = None
    return out


def check(d=None, files=None):
    """Return a list of REJECT lines; empty means the committed record reproduces."""
    d = d or inputs()
    got = render(d)
    files = files or committed()
    bad = []
    if CF in json.loads(got["license-map.json"])["map"]:
        bad.extend(check_cf_licence(d["darling_files"], files))
    for name in OUTPUTS:
        if files[name] != got[name]:
            bad.append("REJECT %s: does not reproduce from the inputs" % name)
    if not bad:
        # Every choice must be the rule's choice on the committed numbers.
        dec = json.loads(files["decision.json"])
        for r in dec["rows"]:
            if r["choice"] != "original" and not r[r["choice"]]["available"]:
                bad.append("REJECT %s: chose an unavailable candidate" % r["lib"])
    return bad


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "write":
        for name, text in render(inputs()).items():
            with open(os.path.join(HERE, name), "w") as f:
                f.write(text)
        print("wrote " + ", ".join(OUTPUTS))
    elif cmd == "check":
        bad = check()
        for b in bad:
            print(b)
        print("decide check: " + ("FAIL" if bad else "PASS"))
        sys.exit(1 if bad else 0)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
