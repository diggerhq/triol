#!/usr/bin/env python3
"""L05-4: grades a runner report (JSON) for one configuration.

  report.py REPORT [--require-tags iso,posix] [--require-libbsd] [--require-ids ID,...]
            [--expect-fail ID,...]

--require-tags: every row with these tags must PASS.
--require-libbsd: every darwin row for a function libbsd provides must PASS
  with provider libbsd.
--require-ids: these rows must PASS.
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
    ap.add_argument("--expect-fail", default="")
    a = ap.parse_args()
    rep = json.load(open(a.report))
    rows = rep["rows"]
    ids = {r["id"] for r in rows}
    bad = []
    tags = {t for t in a.require_tags.split(",") if t}
    need = {t for t in a.require_ids.split(",") if t}
    if need - ids:
        bad.append("unknown required rows %s" % sorted(need - ids))
    for r in rows:
        if r["id"] in need and r["status"] != "PASS":
            bad.append("%s %s (required)" % (r["status"], r["id"]))
        if r["tag"] in tags and r["status"] != "PASS":
            bad.append("%s %s (%s required)" % (r["status"], r["id"], r["tag"]))
        if a.require_libbsd and r["tag"] == "darwin" and r["op"] in LIBBSD_OPS:
            if r["status"] != "PASS" or r["provider"] != "libbsd":
                bad.append("%s %s via %s (libbsd required)" % (r["status"], r["id"], r["provider"]))
    failed = {r["id"] for r in rows if r["status"] == "FAIL"}
    if a.expect_fail:
        want = set(a.expect_fail.split(","))
        if failed != want:
            bad.append("expected failures %s, observed %s" % (sorted(want), sorted(failed)))
    elif failed and not bad:
        bad = ["unexpected FAIL %s" % i for i in sorted(failed)]
    by_tag = {}
    for r in rows:
        k = by_tag.setdefault(r["tag"], {"PASS": 0, "FAIL": 0, "UNAVAILABLE": 0})
        k[r["status"]] += 1
    print("L05-4 grade %s: %s; %s" % (
        rep["backend"], " ".join("%s=%d/%d/%d" % (t, v["PASS"], v["FAIL"], v["UNAVAILABLE"])
                                 for t, v in sorted(by_tag.items())),
        ("OK" if not bad else "NOT OK")))
    for b in bad:
        print("  " + b)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
