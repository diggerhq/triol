#!/usr/bin/env python3
"""F08-5 comparator tests. Test configuration only: the transcripts here are synthetic
(built from F08's cases.json), never guest evidence. A completed case that matches the
oracle must pass; a wrong expected or observed stdout, stderr or exit status must fail;
so must a moved divergence, a PANIC or records after a launch ended.
"""
import copy
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]
CMP = HERE / "tools/compare.py"
CASES = json.loads((ROOT / "runtime/languages/tests/cases/cases.json").read_text())
VEC = json.loads((HERE / "vectors/f08-5-v0.json").read_text())
MAC = json.loads((ROOT / "runtime/languages/reference/gofmt.mac.json").read_text())


def transcript(runs, chunk=7):
    """runs: [(launch, stdout bytes, stderr bytes, end line tail)]"""
    out = ["T0 BOOT 14"]
    for n, so, se, end in runs:
        out.append(f"T0 START {n}")
        for fd, b in ((1, so), (2, se)):
            for i in range(0, len(b), chunk):
                out.append(f"T0 DATA {n} {fd} {b[i:i + chunk].hex()}")
        out.append(f"T0 {end.split()[0]} {n} {' '.join(end.split()[1:])}")
    return out + ["T0 CLEAN 0 0", "T0 END"]


def oracle_runs(cases):
    return [(i + 1, c["expect"]["stdout"].encode(), c["expect"]["stderr"].encode(),
             f"EXIT {c['expect']['exit']}") for i, c in enumerate(cases["cases"])]


def oracle_vector():
    v = copy.deepcopy(VEC)
    v["launches"] = [{"launch": i + 1, "case": c["id"], "expect": "oracle"}
                     for i, c in enumerate(CASES["cases"])]
    return v


def run(lines, vector, cases=CASES, mac=MAC):
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        (t / "s.txt").write_text("\n".join(lines) + "\n", encoding="latin-1")
        for name, obj in (("v.json", vector), ("c.json", cases), ("m.json", mac)):
            (t / name).write_text(json.dumps(obj))
        p = subprocess.run([sys.executable, "-I", str(CMP), str(t / "s.txt"), "--vectors", str(t / "v.json"),
                            "--cases", str(t / "c.json"), "--mac", str(t / "m.json")],
                           capture_output=True, text=True)
        return p.returncode, (p.stdout + p.stderr).strip().splitlines()[-1]


def main():
    fails = 0

    def expect(name, want_ok, rc_line):
        nonlocal fails
        rc, line = rc_line
        ok = (rc == 0) == want_ok
        fails += not ok
        print(f"{'PASS' if ok else 'FAIL'} {name}: rc={rc} {line}")

    ov, good = oracle_vector(), oracle_runs(CASES)
    expect("oracle completed, matches", True, run(transcript(good), ov))
    expect("oracle completed, one DATA per byte", True, run(transcript(good, chunk=1), ov))
    r = copy.deepcopy(good); r[0] = (1, r[0][1][:-1] + b"X", r[0][2], r[0][3])
    expect("neg observed stdout byte changed", False, run(transcript(r), ov))
    r = copy.deepcopy(good); r[0] = (1, r[0][1], r[0][2], "EXIT 1")
    expect("neg observed exit status wrong", False, run(transcript(r), ov))
    r = copy.deepcopy(good); r[1] = (2, r[1][1], r[1][2] + b"\n", r[1][3])
    expect("neg observed stderr extra byte", False, run(transcript(r), ov))
    r = copy.deepcopy(good); r[1] = (2, r[1][2], r[1][1], r[1][3])
    expect("neg stdout and stderr swapped", False, run(transcript(r), ov))
    c = copy.deepcopy(CASES); c["cases"][0]["expect"]["stdout"] += " "
    expect("neg wrong expected stdout (oracle)", False, run(transcript(good), ov, cases=c))
    c = copy.deepcopy(CASES); c["cases"][1]["expect"]["exit"] = 1
    expect("neg wrong expected exit status (oracle)", False, run(transcript(good), ov, cases=c))
    m = copy.deepcopy(MAC); m["status"] = "captured"
    m["cases"] = {k["id"]: dict(k["expect"]) for k in CASES["cases"]}
    expect("mac column filled, matches", True, run(transcript(good), ov, mac=m))
    m["cases"]["format_ok"]["stdout"] = "package main\n"
    expect("neg mac column differs", False, run(transcript(good), ov, mac=m))
    expect("neg signal instead of exit", False,
           run(transcript([good[0], (2, b"", b"", "SIGNAL 6")]), ov))

    # Today's vector: each launch must end in its recorded divergence.
    div = [(l["launch"], b"", b"", f"FAULT {l['expect']['fault']}") for l in VEC["launches"]]
    expect("divergence vector, recorded faults", True, run(transcript(div), VEC))
    d = copy.deepcopy(div); d[1] = (2, b"", b"", "FAULT UNRESOLVED_SYMBOL")
    expect("neg divergence moved", False, run(transcript(d), VEC))
    d = copy.deepcopy(div); d[0] = (1, b"hi", b"", "EXIT 0")
    expect("neg launch ran instead of recorded fault", False, run(transcript(d), VEC))
    expect("neg launch missing", False, run(transcript(div[:2]), VEC))
    lines = transcript(div); lines.insert(3, "T0 PANIC injected")
    expect("neg panic line", False, run(lines, VEC))
    lines = transcript(div); lines.insert(4, "T0 DATA 1 1 00")
    expect("neg record after launch end", False, run(lines, VEC))

    print("COMPARE TESTS PASS" if not fails else f"COMPARE TESTS FAIL ({fails})")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
