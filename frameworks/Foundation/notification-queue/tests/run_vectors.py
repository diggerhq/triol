#!/usr/bin/env python3
"""Run tests/vectors.json against a build of tests/nq_driver.

usage: run_vectors.py DRIVER VECTORS [--expect-fail NAME]...
Prints PASS/FAIL per vector with the first divergence. Exit 0 iff every vector
passes, or, with --expect-fail, iff exactly the named vectors fail.
"""
import json
import subprocess
import sys


def run(driver, vec):
    p = subprocess.run([driver], input="\n".join(vec["script"]) + "\n", capture_output=True, text=True, timeout=60)
    got = p.stdout.splitlines()
    if p.returncode != 0:
        return f"driver exit {p.returncode}: {p.stderr.strip()[:400]}"
    exp = vec["expect"]
    for i in range(max(len(got), len(exp))):
        g = got[i] if i < len(got) else "<end>"
        e = exp[i] if i < len(exp) else "<end>"
        if g != e:
            return f"first divergence at line {i + 1}: expected {e!r}, got {g!r}"
    return None


def main():
    args = sys.argv[1:]
    if len(args) < 2:
        print(__doc__)
        return 2
    driver, path, rest = args[0], args[1], args[2:]
    want_fail = set()
    while rest:
        if rest[0] != "--expect-fail" or len(rest) < 2:
            print(__doc__)
            return 2
        want_fail.add(rest[1])
        rest = rest[2:]
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    assert doc.get("v") == 0, "vectors must be v=0"
    names = [v["name"] for v in doc["vectors"]]
    unknown = want_fail - set(names)
    if unknown:
        print(f"unknown vector names: {sorted(unknown)}")
        return 2
    failed = set()
    for v in doc["vectors"]:
        err = run(driver, v)
        if err:
            failed.add(v["name"])
            print(f"FAIL {v['name']}: {err}")
        else:
            print(f"PASS {v['name']}")
    print(f"{len(names) - len(failed)}/{len(names)} vectors passed")
    if want_fail:
        return 0 if failed == want_fail else 1
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(main())
