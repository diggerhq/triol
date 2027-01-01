#!/usr/bin/env python3
"""Reject any table row that the build does not reproduce.

Original code (Apache-2.0).
usage: verify.py <table.json> <inventory.json> [ninja.log]
A row is reproduced when the inventory from a build.sh run has the same image
path with an arm64 slice of the same type and install name. With the build's
ninja.log, each recorded failure must also appear there as FAILED. Exit 1 on
any unreproduced row or failure, naming each.
"""
import json, sys


def main(table, inv, log=None):
    rows = json.load(open(table))["rows"]
    seen = {}
    for img in json.load(open(inv))["images"]:
        for s in img["slices"]:
            if s["arch"] == "arm64":
                seen[img["path"]] = (s["type"], s["id"])
    bad = [r["image"] for r in rows if seen.get(r["image"]) != (r["type"], r["install_name"])]
    for b in bad:
        print(f"REJECT not reproduced by build: {b}")
    print(f"{len(rows) - len(bad)}/{len(rows)} rows reproduced")
    if log:
        failed = {l.split()[1] for l in open(log, errors="replace") if l.startswith("FAILED: ")}
        recorded = [f["target"] for f in json.load(open(table)).get("failures", [])]
        badf = [t for t in recorded if t not in failed]
        for t in badf:
            print(f"REJECT failure not in build log: {t}")
        print(f"{len(recorded) - len(badf)}/{len(recorded)} failures reproduced")
        bad += badf
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None))
