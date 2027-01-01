#!/usr/bin/env python3
"""Apply the H01 machine rules to candidates.json and name exactly one machine.

usage: select.py [candidates.json]      prints the selection, exit 0
       select.py --selftest             mutation tests, exit 0 when all hold
A rule passes only on literal true; false or "unknown" fails it. Zero or
several passing candidates is an error (NONE / AMBIGUOUS), never a guess.
Original code (Apache-2.0), H01.
"""
import copy
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def select(doc: dict) -> str:
    if doc.get("v") != 0:
        raise ValueError("VERSION")
    rules = doc["rules"]
    passing = []
    for c in doc["candidates"]:
        missing = [r for r in rules if r not in c]
        if missing:
            raise ValueError(f"MISSING {c['id']} {missing[0]}")
        if all(c[r] is True for r in rules):
            passing.append(c["id"])
    if not passing:
        raise ValueError("NONE")
    if len(passing) > 1:
        raise ValueError("AMBIGUOUS " + " ".join(passing))
    return passing[0]


def selftest() -> int:
    base = json.loads((HERE / "candidates.json").read_text())
    winner = "mnt-reform2-rcore-rk3588"
    cases = [("as-recorded", lambda d: None, winner)]
    for rule in base["rules"]:
        def kill(d, rule=rule):
            next(c for c in d["candidates"] if c["id"] == winner)[rule] = "unknown"
        cases.append((f"winner-{rule}-unknown", kill, "NONE"))

    def x13s_uart(d):
        c = next(c for c in d["candidates"] if c["id"] == "lenovo-thinkpad-x13s")
        c["debug_uart"] = True
        c["docs_public"] = True
    cases.append(("second-candidate-qualifies", x13s_uart, "AMBIGUOUS"))
    cases.append(("missing-rule-field", lambda d: d["candidates"][0].pop("debug_uart"), "MISSING"))
    cases.append(("string-true-is-not-true", lambda d: d["candidates"][0].update(debug_uart="true"), "NONE"))
    cases.append(("bad-version", lambda d: d.update(v=1), "VERSION"))
    fails = 0
    for name, mutate, want in cases:
        d = copy.deepcopy(base)
        mutate(d)
        try:
            got = select(d)
        except ValueError as e:
            got = str(e).split(" ")[0]
        ok = got == want
        fails += not ok
        print(f"{'ok  ' if ok else 'FAIL'} select {name:42} expect={want:10} got={got}")
    print("H01 select:", "FAIL" if fails else "ok")
    return 1 if fails else 0


def main(argv):
    if argv[1:] == ["--selftest"]:
        return selftest()
    path = Path(argv[1]) if len(argv) > 1 else HERE / "candidates.json"
    try:
        print(select(json.loads(path.read_text())))
        return 0
    except ValueError as e:
        print(f"H01 select error: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
