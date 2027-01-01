#!/bin/sh
set -eu
cd "$(dirname "$0")/../../.."
python3 -IB - <<'PY'
import hashlib
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))
from qa.demos.demo import build_index

root = Path("qa/gates/native")
raw = (root / "results.json").read_bytes()
r = json.loads(raw)
n, g, h = r["native"], r["guest"], r["held_out"]
assert (r["v"], r["gate"], r["verdict"]) == (0, "G2", "pass")
assert json.loads(Path("qa/gates/raw/grade.json").read_text())["verdict"] == "pass"
assert n["cases"] == 20 and n["sessions"] * n["repeats"] == 6
for key in ("sha256", "inputs_sha256", "outcomes_sha256"):
    assert n[key] == g[key] and re.fullmatch("[0-9a-f]{64}", n[key]), key
runs = g["boots_per_case"] * g["layouts"]
assert runs == 4 and g["mismatches"] == 0
assert len(g["comparisons"]) == 5
assert set(g["comparisons"].values()) == {runs * n["cases"]}
assert min(g["main_fetch"], g["main_svc"]) >= runs * n["cases"]
pairs = h["input_outcome_sha256"]
assert len(pairs) == len({a for a, b in pairs}) == 5
assert all(re.fullmatch("[0-9a-f]{64}", x) for pair in pairs for x in pair)
assert h["native_grade"] == "not-graded-native"
assert h["guest_rule_matches"] == runs * len(pairs)

demo = root / "e07"
ticket = r["e07"]["ticket"]
row, = build_index(demo / "ledger.jsonl")
assert row["rung"] == 3 and row["ticket"] == ticket and row["echoed"]
assert row["status"] == "accepted" and row["grade"] == "pass"
assert row["a08"] == "pass pass" and not row["stand_in"]
bundle = demo / ticket
record = json.loads((bundle / "run.json").read_text())
assert record["expected"] == json.loads((demo / "expect.json").read_text())
assert hashlib.sha256((bundle / "demo.cast").read_bytes()).hexdigest() == r["e07"]["cast_sha256"]
# Pin private observations that cannot be recomputed from the public recording.
assert hashlib.sha256(raw).hexdigest() == "aa1574bd0ad3b181d11c1e3498dce05adebb7d9a209d91455a2bf72f6480f436"
print("G2 offline evidence consistent, E07 rung 3 replay passed")
PY
