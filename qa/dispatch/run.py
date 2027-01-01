# SPDX-License-Identifier: Apache-2.0
import argparse
import json
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("build", type=Path)
parser.add_argument("--seed", type=int, choices=range(1, 101), metavar="1..100")
parser.add_argument("--strict", action="store_true")
args = parser.parse_args()
seeds = [args.seed] if args.seed else range(1, 101)
results = {}
for case, diagnostic in (("core", ""), ("mutant", "FAIL finished == width"),
                         ("clock", "UNSUPPORTED 2"), ("timeout", "UNSUPPORTED 3"), ("target", "UNSUPPORTED 5")):
    binary = args.build / ("mutant" if case == "mutant" else "real")
    passed = unsupported = 0
    for seed in seeds:
        cmd = [binary, case, str(seed)]
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
        outcome = p.returncode, p.stderr.strip()
        if case == "mutant" and outcome == (1, diagnostic):
            passed += 1
        elif case != "mutant" and outcome == (0, ""):
            passed += 1
        elif case in ("target", "timeout", "clock") and outcome == (77, diagnostic):
            unsupported += 1
        else:
            raise SystemExit(f"{case} seed={seed} unexpected {outcome}")
    results[case] = {"caught" if case == "mutant" else "passed": passed,
                     "unsupported": unsupported}
print(json.dumps(results, sort_keys=True))
if args.strict and any(r["unsupported"] for r in results.values()):
    raise SystemExit(1)
