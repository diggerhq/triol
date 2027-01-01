#!/usr/bin/env python3
"""E04 negative control: removing one app from the corpus changes exactly
the counts of the symbols and selectors that app needs, by one, and nothing
else. Runs for every app (or the ones named) on real E01 data.

Usage: control.py --e01 DIR --detail DIR [ID ...]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import demand  # noqa: E402


def counts(files):
    syms = {}
    for line in files["matrix.tsv"].splitlines()[1:]:
        n, _o, _k, lib, sym, _ids = line.split("\t")
        syms[(lib, sym)] = int(n)
    sels = {}
    for line in files["ranked/selectors.tsv"].splitlines()[1:]:
        _r, n, s = line.split("\t")
        sels[s] = int(n)
    return syms, sels


def diff(full, less, app):
    """Problems with `less` (corpus without `app`) against `full`."""
    bad = []
    for name, a, b, need in (("symbol", full[0], less[0], app["binds"]), ("selector", full[1], less[1], app["selectors"])):
        for k in set(a) | set(b):
            want = a.get(k, 0) - (1 if k in need else 0)
            got = b.get(k, 0)
            if want != got:
                bad.append(f"{name} {k}: expected {want}, got {got}")
    return bad


def main(argv):
    args = argv[1:]
    e01 = args[args.index("--e01") + 1]
    det = args[args.index("--detail") + 1]
    only = [a for i, a in enumerate(args) if not a.startswith("--") and args[i - 1] not in ("--e01", "--detail")]
    owners = demand.Owners()
    apps = demand.load(e01, det)
    full = counts(demand.build(apps, owners))
    failed = 0
    for app in apps:
        if only and app["id"] not in only:
            continue
        less = counts(demand.build([a for a in apps if a is not app], owners))
        bad = diff(full, less, app)
        changed = sum(1 for k in full[0] if full[0][k] != less[0].get(k, 0))
        gone = sum(1 for k in full[0] if k not in less[0])
        if bad:
            failed += 1
            print(f"CONTROL FAIL without {app['id']}: {len(bad)} unexpected, first {bad[:3]}")
        else:
            print(f"CONTROL OK without {app['id']}: {changed} symbol counts drop by 1 "
                  f"(= its {len(app['binds'])} binds; {gone} leave the matrix), all others unchanged")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
