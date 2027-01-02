#!/usr/bin/env python3
"""Negative controls for F08. Each mutant must be rejected by the same comparisons
tools/check.py uses. Usage: python3 -I tests/negatives.py BUILD_DIR (after check.py built it)."""
import copy
import json
import os
import struct
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import check  # noqa: E402
import gofacts  # noqa: E402

fails = 0


def expect_reject(name, probs, code):
    global fails
    hit = [p for p in probs if p.startswith(code)]
    if hit:
        print(f"neg {name}: rejected {hit[0][:110]}")
    else:
        print(f"neg {name}: NOT REJECTED (wanted {code}, got {probs})")
        fails += 1


def mutant(src, patch):
    b = bytearray(open(src, "rb").read())
    patch(b)
    fd, p = tempfile.mkstemp(suffix=".macho")
    os.write(fd, bytes(b))
    os.close(fd)
    return p


def main(out):
    subj = os.path.join(out, "gofmt.darwin-arm64")
    routes = check.load(check.ROUTES)
    exports = gofacts.c04_exports(check.C04)
    pinned = check.load(check.REPORT)
    pin = check.load(check.PIN)
    made = []

    # 1. Flag the image two-level: the pinned namespace must no longer match.
    def twolevel(b):
        (flags,) = struct.unpack_from("<I", b, 24)
        struct.pack_into("<I", b, 24, flags | 0x80)
    p = mutant(subj, twolevel)
    made.append(p)
    expect_reject("twolevel-flag", check.cmp_report(gofacts.report(p, routes, exports), pinned), "DRIFT")
    expect_reject("twolevel-hash", check.cmp_pin(pin, check.sha(p)), "BAD_HASH")

    # 2. Rename one bound import: it has no route and the inventory drifts.
    def rename(b):
        i = b.find(b"@_open\0")
        assert i > 0
        b[i + 5] = ord("N")
    p = mutant(subj, rename)
    made.append(p)
    expect_reject("renamed-import", check.cmp_report(gofacts.report(p, routes, exports), pinned), "UNROUTED")

    # 3. Drop a requirement from the routing table: its symbols become unrouted.
    r2 = copy.deepcopy(routes)
    del r2["requirements"]["R2-tsd"]
    expect_reject("route-dropped", check.cmp_report(gofacts.report(subj, r2, exports), pinned), "UNROUTED")

    # 4. Shrink tlsinit's scan bound from 512 to 256 words (cmp x0, #0x200 -> #0x100).
    def scan(b):
        old, new = struct.pack("<I", 0xF108001F), struct.pack("<I", 0xF104001F)
        assert b.count(old) >= 1
        sym_off = None
        rep = gofacts.read_macho(bytes(b))
        for addr, name in rep["_symbols"].items():
            if name == "_runtime.tlsinit":
                sym_off = addr - 0x100000000
        i = b.find(old, sym_off, sym_off + 0x200)
        assert i > 0
        b[i:i + 4] = new
    p = mutant(subj, scan)
    made.append(p)
    expect_reject("tls-scan-bound", check.cmp_report(gofacts.report(p, routes, exports), pinned), "TLS_EVIDENCE")

    # 5. Truncated image: the reader refuses instead of guessing.
    p = mutant(subj, lambda b: b.__delitem__(slice(4096, None)))
    made.append(p)
    try:
        gofacts.report(p, routes, exports)
        print("neg truncated: NOT REJECTED")
        globals()["fails"] += 1
    except gofacts.Bad as e:
        print(f"neg truncated: rejected {e}")

    # 6. Planner: the survey answer (no refusal) must not satisfy the subject's link pin.
    expect_reject("plan-swap", check.cmp_plan(pin["plan"]["subject_survey"], pin["plan"]["subject_link"], "x"), "PLAN_")

    # 7. Oracle: a changed expected stderr or exit is caught.
    cases = check.load(os.path.join(check.CASES, "cases.json"))
    c = next(c for c in cases["cases"] if c["id"] == "syntax_error")
    got = check.run_case(os.path.join(out, "gofmt.host"), c)
    bad = dict(c["expect"], exit=0)
    expect_reject("oracle-exit", check.cmp_run(got, bad, "syntax_error"), "ORACLE_")
    bad = dict(c["expect"], stderr=c["expect"]["stderr"].replace("4:9", "4:8"))
    expect_reject("oracle-stderr", check.cmp_run(got, bad, "syntax_error"), "ORACLE_")

    for p in made:
        os.unlink(p)
    if fails:
        print(f"NEGATIVES FAIL: {fails}")
        return 1
    print("NEGATIVES PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main(os.path.abspath(sys.argv[1])))
