#!/usr/bin/env python3
"""Reject any table row that the build does not reproduce.

Original code (Apache-2.0).
usage: verify.py <table.json> <inventory.json>
A row is reproduced when the inventory from a build.sh run has the same image
path with an arm64 slice of the same type and install name. Exit 1 on any
unreproduced row, naming each.
"""
import json, sys


def main(table, inv):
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
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], sys.argv[2]))
