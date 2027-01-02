#!/usr/bin/env python3
"""L05: pin the I01 import of Darling's Libc.

  lock.py write LOCK IMPORT_JSON   record files, licences and tree digest
  lock.py check LOCK IMPORT_JSON   fail unless a fresh import matches

IMPORT_JSON is `imports.py --json import` output. Original Tirol code.
"""
import json
import sys

KEYS = ("files", "licenses", "tree_sha256", "a11_records")


def main(argv):
    mode, lock, imp = argv
    got = json.load(open(imp))
    if not got.get("ok") or got.get("errors"):
        print("import failed:", json.dumps(got.get("errors"))[:2000])
        return 1
    cur = {k: got[k] for k in KEYS}
    if mode == "write":
        with open(lock, "w") as f:
            json.dump(cur, f, indent=2, sort_keys=True)
            f.write("\n")
        return 0
    want = json.load(open(lock))
    bad = [k for k in KEYS if want.get(k) != cur[k]]
    for k in bad:
        print("LOCK MISMATCH %s: lock %s, import %s" % (k, json.dumps(want.get(k)), json.dumps(cur[k])))
    if not bad:
        print("import matches lock: %d files, tree %s" % (cur["files"], cur["tree_sha256"]))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
