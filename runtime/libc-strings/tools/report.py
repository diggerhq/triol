#!/usr/bin/env python3
"""L05-4: grades a runner report (JSON) for one configuration.

  report.py REPORT [--require-tags iso,posix] [--require-libbsd] [--require-ids ID,...]
            [--divergences FILE --host BACKEND] [--expect-fail ID,...]

--require-tags: every row with these tags must PASS.
--require-libbsd: every darwin row for a function libbsd provides must PASS
  with provider libbsd.
--require-ids: these rows must PASS.
--divergences/--host: rows listed for BACKEND must FAIL and are exempt from
  the requirements above; they are expected failures under --expect-fail too.
--expect-fail: the run must fail exactly these rows (negative control).
Exit 0 when the configuration meets its expectation, else 1.
"""
import argparse
import json
import sys

LIBBSD_OPS = {"strlcpy", "strlcat", "strnstr", "heapsort", "mergesort", "mergesort_stable", "strtonum"}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("report")
    ap.add_argument("--require-tags", default="")
    ap.add_argument("--require-libbsd", action="store_true")
    ap.add_argument("--require-ids", default="")
    ap.add_argument("--divergences")
    ap.add_argument("--host", default="")
    ap.add_argument("--expect-fail", default="")
    a = ap.parse_args()
    rep = json.load(open(a.report))
    rows = rep["rows"]
    ids = {r["id"] for r in rows}
    div = set()
    if a.divergences:
        for line in open(a.divergences, encoding="utf-8"):
            if line.strip() and not line.startswith("#"):
                host, rid, _ = line.rstrip("\n").split("\t", 2)
                if rid not in ids:
                    print("divergence names unknown row %s" % rid)
                    return 1
                if host == a.host:
                    div.add(rid)
    bad = []
    tags = {t for t in a.require_tags.split(",") if t}
    need = {t for t in a.require_ids.split(",") if t}
    if need - ids:
        bad.append("unknown required rows %s" % sorted(need - ids))
    for r in rows:
        if r["id"] in div:
            if r["status"] != "FAIL" and not a.expect_fail:
                bad.append("%s %s: listed divergence did not fail (stale entry?)" % (r["status"], r["id"]))
            continue
        if r["id"] in need and r["status"] != "PASS":
            bad.append("%s %s (required)" % (r["status"], r["id"]))
        if r["tag"] in tags and r["status"] != "PASS":
            bad.append("%s %s (%s required)" % (r["status"], r["id"], r["tag"]))
        if a.require_libbsd and r["tag"] == "darwin" and r["op"] in LIBBSD_OPS:
            if r["status"] != "PASS" or r["provider"] != "libbsd":
                bad.append("%s %s via %s (libbsd required)" % (r["status"], r["id"], r["provider"]))
    failed = {r["id"] for r in rows if r["status"] == "FAIL"}
    if a.expect_fail:
        want = set(a.expect_fail.split(",")) | div
        if failed != want:
            bad = ["expected failures %s, observed %s" % (sorted(want), sorted(failed))]
        else:
            bad = []
    elif failed - div and not bad:
        bad = ["unexpected FAIL %s" % i for i in sorted(failed - div)]
    s = rep["summary"]
    by_tag = {}
    for r in rows:
        k = by_tag.setdefault(r["tag"], {"PASS": 0, "FAIL": 0, "UNAVAILABLE": 0})
        k[r["status"]] += 1
    print("L05-4 grade %s: %s; %s" % (
        rep["backend"], " ".join("%s=%d/%d/%d" % (t, v["PASS"], v["FAIL"], v["UNAVAILABLE"])
                                 for t, v in sorted(by_tag.items())),
        ("OK" if not bad else "NOT OK") + (" (%d known divergences failed as listed)" % len(div) if div else "")))
    for b in bad:
        print("  " + b)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
