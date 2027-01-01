"""Check bridge/CFTirolBridge.c's table against vectors/toll-free.json and the
runtime IDs extracted from the pinned source (vectors/upstream-facts.json)."""
import json
import re
import sys


def main(src, tollfree, facts):
    text = open(src).read()
    m = re.search(r"/\* BEGIN TOLL-FREE TABLE \*/(.*?)/\* END TOLL-FREE TABLE \*/", text, re.S)
    if not m:
        raise SystemExit("bridge table markers missing")
    rows = re.findall(r"\{\s*_kCFRuntimeID(\w+),\s*\"(\w+)\"\s*\}", m.group(1))
    ids = json.load(open(facts))["runtime_ids"]
    vec = json.load(open(tollfree))
    want = [(p["cf"], p["isa"]) for p in vec["pairs"]]
    errors = []
    for cf, _ in rows:
        if cf not in ids:
            errors.append(f"{cf} is not a runtime id in the pinned source")
    if rows != want:
        errors.append(f"table {rows} != vector {want}")
    tids = [ids.get(cf) for cf, _ in rows]
    if len(set(tids)) != len(tids):
        errors.append("two entries for one type id")
    if errors:
        for e in errors:
            print("R03 bridge table:", e)
        print("R03 bridge table: FAIL")
        return 1
    print(f"R03 bridge table: PASS ({len(rows)} toll-free types)")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:4]))
