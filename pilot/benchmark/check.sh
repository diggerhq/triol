#!/bin/sh
# P03 checks, offline, Linux, standard-library Python only. Grader tests and negative controls,
# then the real guest path (blocked until P02 lands) and the blocked-step ranking.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/p03.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cd "$here"
python3 -m unittest -v test_benchmark
python3 benchmark.py run --executor guest --work "$tmp/gw" --out "$tmp/guest"
python3 benchmark.py run --executor stub-blocked --work "$tmp/bw" --out "$tmp/blocked" >/dev/null
python3 benchmark.py run --executor stub-replay --work "$tmp/rw" --out "$tmp/replay" >/dev/null
# the committed ranking must still be what the stub produces from requirements.json
python3 -I - "$here/evidence/stub-blocked/grade.json" "$tmp/blocked/grade.json" <<'PY'
import json, sys
a, b = (json.load(open(p)) for p in sys.argv[1:])
k = ("blocked_by_capability", "blocked_by_owner", "cases", "steps")
if [a[x] for x in k] != [b[x] for x in k]:
    sys.exit("evidence/stub-blocked/grade.json is stale: rerun benchmark.py run --executor stub-blocked")
PY
echo "P03 check OK"
