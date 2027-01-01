"""Grades the stub stand-in's AX tree against the Mac captures (test configuration).

    python3 frameworks/AppKit/ax/tests/grade.py STANDIN_BIN --out EVIDENCE.json

Runs every case in vectors.json, converts the guest-shaped tree with the E02
converter (qa/reference-gui/gui.py to_e03) and diffs it with qa/visual/axdiff.
Exit 0 when every case meets its expectation, 1 otherwise.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import importlib.util
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT))
from qa.visual import axdiff  # noqa: E402

spec = importlib.util.spec_from_file_location("e02_gui", ROOT / "qa/reference-gui/gui.py")
gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gui)


def serve(binary, args, lines):
    p = subprocess.run([binary, *args], input="".join(l + "\n" for l in lines), capture_output=True,
                       text=True, timeout=30)
    return p.returncode, p.stdout.splitlines(), p.stderr


def strip_frames(n):
    n = copy.deepcopy(n)
    n.pop("frame", None)
    n["children"] = [strip_frames(c) for c in n.get("children", [])]
    if not n["children"]:
        n.pop("children")
    return n


def e03(raw_windows, viewport):
    # Same origin rule as gui.ProbeBackend: the content area is the bottom of the window.
    main = next((w for w in raw_windows if w.get("identifier") == "main"), raw_windows[0])
    bx, by, bw, bh = main["frame"]
    return gui.main_window(raw_windows, (bx, by + int(bh) - viewport["h"]))


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def run_case(binary, case, viewport):
    reqs = [json.dumps(r, separators=(",", ":")) for r in case["requests"]]
    rc, out, err = serve(binary, case["args"], reqs)
    res = {"name": case["name"], "reference": case["reference"], "reference_sha256": sha(ROOT / case["reference"]),
           "compare": case["compare"], "expect": case["expect"], "server_exit": rc}
    resp = [json.loads(l) for l in out]
    if rc != 0 or len(resp) != len(reqs) or not all(r.get("ok") for r in resp):
        res.update(status="error", detail={"responses": resp, "stderr": err})
        return res
    actual = e03(resp[-1]["windows"], viewport)
    expected = json.loads((ROOT / case["reference"]).read_text())
    if case["compare"] == "structure":
        actual, expected = strip_frames(actual), strip_frames(expected)
    diffs = axdiff.diff(expected, actual)
    res["actual"] = actual
    res["diffs"] = diffs
    if case["expect"] == "record":
        res["status"] = "recorded"
    elif case["expect"] == "pass":
        res["status"] = "pass" if not diffs else "fail"
    else:
        want = case.get("expect_diffs", [])
        found = all(any(all(d.get(k) == v for k, v in w.items()) for d in diffs) for w in want)
        res["status"] = "pass" if diffs and found else "fail"
    return res


def run_protocol(binary, vec):
    lines = ["{\"op\":\"" + "x" * 1100 + "\"}" if p["request"] == "LONG" else p["request"] for p in vec]
    rc, out, _ = serve(binary, [], lines)
    results = []
    for p, line in zip(vec, out + [None] * (len(vec) - len(out))):
        got = json.loads(line) if line else None
        results.append({"request": p["request"][:80], "expected": p["response"], "actual": got,
                        "status": "pass" if got == p["response"] else "fail"})
    return {"name": "protocol", "server_exit": rc, "status": "pass" if rc == 0 and all(
        r["status"] == "pass" for r in results) and len(out) == len(vec) else "fail", "steps": results}


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("--out")
    a = ap.parse_args(argv)
    vec = json.loads((HERE / "vectors.json").read_text())
    cases = [run_case(a.binary, c, vec["viewport"]) for c in vec["cases"]]
    cases.append(run_protocol(a.binary, vec["protocol"]))
    for c in cases:
        extra = f" ({len(c['diffs'])} diff(s))" if "diffs" in c else ""
        print(f"{c['status'].upper()} {c['name']}{extra}")
        if c["status"] in ("fail", "error"):
            print(json.dumps({k: c.get(k) for k in ("diffs", "detail", "steps")}, indent=1)[:4000])
    ok = all(c["status"] in ("pass", "recorded") for c in cases)
    if a.out:
        Path(a.out).write_text(json.dumps({"v": 0, "kind": "u11-host-run", "status": "pass" if ok else "fail",
                                           "cases": cases}, indent=1) + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
