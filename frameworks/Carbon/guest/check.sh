#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$here/build.sh" "$tmp"
python3 -I - "$root" "$tmp/Carbon" <<'PY'
import csv, pathlib, subprocess, sys
matrix = pathlib.Path(sys.argv[1]) / "research/v2-demand/matrix.tsv"
with matrix.open() as f:
    wanted = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
              if r["lib"].endswith("/Carbon.framework/Versions/A/Carbon")
              and "ghostty" in r["app_ids"].split(",")}
exports = subprocess.check_output(["llvm-nm", "-gjU", sys.argv[2]], text=True).splitlines()
if len(wanted) != 7 or set(exports) != wanted:
    sys.exit(f"Carbon export mismatch {wanted ^ set(exports)}")
print("PASS all seven Ghostty Carbon exports")
PY
cd "$root/runtime/start"
cargo build --locked --quiet --bin tstart --target-dir target
for part in fixtures guest harness; do
    sh "$part/build.sh" "$tmp"
done
python3 -I "$here/tests/run.py" "$tmp"
