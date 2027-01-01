#!/usr/bin/env python3
"""F08-5 comparator: read a T0 transcript (a qa.runner.t0 record JSON or plain serial
text), group records by launch and judge each launch against vectors/f08-5-v0.json.

- expect "oracle": the launch must end `T0 EXIT n code`, and the bytes it wrote to fd 1
  and fd 2 (DATA records, concatenated in order) and its exit status must equal the F08
  case in cases.json byte for byte. The Mac column is compared the same way once
  gofmt.mac.json is filled in; while it is a stub the column reads `pending`.
- expect {"fault": R}: the launch must end `T0 FAULT n R` with no DATA (today's
  first divergence). Any other ending fails, including a run that got further, so a
  moved divergence is noticed and routed.

Usage: tools/compare.py TRANSCRIPT [--vectors V] [--cases C] [--mac M] [--json OUT]
Exit 0 only if every launch matches.
"""
import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parents[1]


def serial_lines(path):
    text = Path(path).read_text(encoding="latin-1")
    try:
        rec = json.loads(text)
    except ValueError:
        return text.splitlines()
    raw = b"".join(bytes.fromhex(e[2]) for e in rec["events"] if e[0] == "serial")
    return raw.decode("latin-1").splitlines()


def launches(lines):
    """{launch: {"data": {fd: bytes}, "end": (kind, value) or None, "bad": [..]}}"""
    out = {}
    for line in lines:
        line = line.rstrip("\r")
        if not line.startswith("T0 "):
            continue
        f = line.split(" ")
        kind = f[1]
        if kind in ("BOOT", "CLEAN", "END"):
            continue
        if kind == "PANIC":
            raise SystemExit(f"compare: {line}")
        n = int(f[2])
        cur = out.setdefault(n, {"data": {}, "end": None, "bad": []})
        if kind == "START":
            continue
        if cur["end"] is not None:
            cur["bad"].append(f"record after end: {line}")
        elif kind == "DATA":
            fd = int(f[3])
            payload = bytes.fromhex(f[4]) if len(f) > 4 else b""
            cur["data"][fd] = cur["data"].get(fd, b"") + payload
        elif kind in ("EXIT", "FAULT", "SIGNAL", "UNSUPPORTED"):
            cur["end"] = (kind, " ".join(f[3:]))
        else:
            cur["bad"].append(f"unknown record: {line}")
    return out


def against(case, got):
    """Differences between an oracle case and a completed launch, [] if identical."""
    want = case["expect"]
    diffs = []
    if got["end"] != ("EXIT", str(want["exit"])):
        diffs.append(f"exit: got {got['end']} want EXIT {want['exit']}")
    for fd, key in ((1, "stdout"), (2, "stderr")):
        g, w = got["data"].get(fd, b""), want[key].encode()
        if g != w:
            diffs.append(f"{key}: got {g!r} want {w!r}")
    return diffs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("transcript")
    ap.add_argument("--vectors", default=str(HERE / "vectors/f08-5-v0.json"))
    ap.add_argument("--cases")
    ap.add_argument("--mac")
    ap.add_argument("--json")
    a = ap.parse_args()
    v = json.loads(Path(a.vectors).read_text())
    cases = {c["id"]: c for c in json.loads(Path(a.cases or ROOT / v["cases"]).read_text())["cases"]}
    mac = json.loads(Path(a.mac or ROOT / v["mac"]).read_text())
    seen = launches(serial_lines(a.transcript))
    report, ok = [], True
    if sorted(seen) != sorted(l["launch"] for l in v["launches"]):
        ok = False
        report.append({"error": f"launches {sorted(seen)} want {[l['launch'] for l in v['launches']]}"})
    for l in v["launches"]:
        n, got = l["launch"], seen.get(l["launch"])
        row = {"launch": n, "case": l["case"]}
        if got is None:
            row.update(result="fail", why="no records")
        elif got["bad"]:
            row.update(result="fail", why=got["bad"])
        elif l["expect"] == "oracle":
            diffs = against(cases[l["case"]], got)
            row.update(host=("match" if not diffs else diffs))
            m = mac.get("cases", {}).get(l["case"]) if mac.get("status") != "pending" else None
            row["mac"] = "pending" if m is None else (against({"expect": m}, got) or "match")
            row["result"] = "pass" if not diffs and row["mac"] in ("match", "pending") else "fail"
        else:
            want = ("FAULT", l["expect"]["fault"])
            if got["end"] == want and not got["data"]:
                row.update(result="pass", divergence=f"FAULT {want[1]}", route=l.get("route"),
                           host="not_run", mac="not_run")
            else:
                row.update(result="fail", why=f"got {got['end']} data {sorted(got['data'])} want {want}")
        ok &= row["result"] == "pass"
        report.append(row)
    for row in report:
        print(json.dumps(row))
    if a.json:
        Path(a.json).write_text(json.dumps({"v": 0, "ok": ok, "launches": report}, indent=1) + "\n")
    print("COMPARE PASS" if ok else "COMPARE FAIL")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
