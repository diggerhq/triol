#!/usr/bin/env bash
# Offline evidence check. No guest or grading claims.
set -euo pipefail
cd "$(dirname "$0")"
for script in preflight.sh run.sh; do bash -n "$script"; done
python3 -I - <<'PY'
import csv
import hashlib
import json
from pathlib import Path

for script in ("boundary.py", "measure.py"):
    compile(Path(script).read_bytes(), script, "exec")
rows = json.loads(Path("../darling-userland/table.json").read_text())["rows"]
system, = [r for r in rows if r["image"].endswith("/libSystem.B.dylib")]
paths = list(dict.fromkeys(system["reexports"]))
paths.remove("/usr/lib/system/libsystem_kernel.dylib")
expected = []
for path in paths[:20]:
    image, = [r["image"] for r in rows if r["install_name"] == path
              and "firstpass" not in r["image"] and not r["image"].endswith("_arm64")]
    expected.append(image)
hashes = {name: digest for digest, name in
          (line.split() for line in Path("SHA256SUMS").read_text().splitlines())}
for filename in ("images.sha256", "results.tsv"):
    if hashlib.sha256(Path(filename).read_bytes()).hexdigest() != hashes[filename]:
        raise SystemExit(f"changed {filename}")
images = {name: digest for digest, name in
          (line.split() for line in Path("images.sha256").read_text().splitlines())}
with open("results.tsv") as f:
    sample = list(csv.DictReader(f, delimiter="\t"))
if len(rows) != 398 or len(paths) != 35 or [r["image"] for r in sample] != expected:
    raise SystemExit("unexpected I02 sample")
weak = {11, 14, 17, 20}
for n, row in enumerate(sample, 1):
    reason = "weak_definition_coalescing" if n in weak else "encryption_info"
    if row["sha256"] != images[row["image"]]:
        raise SystemExit(f"wrong image hash in row {n}")
    if row["reason"] != reason or row["classification"] != "new":
        raise SystemExit(f"unexpected stop in row {n}")
print("I02-2 offline evidence OK (20/398)")
PY
