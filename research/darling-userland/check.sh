#!/bin/sh
# I02 check. Always: offline self-test of the tooling (positive + negative control).
# With RESULTS=<dir> (the OUT of a build.sh run): verify every row of table.json
# is reproduced by that build's inventory.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
python3 -I "$HERE/tests/selftest.py"
if [ -n "${RESULTS:-}" ]; then
  python3 -I "$HERE/verify.py" "$HERE/table.json" "$RESULTS/inventory.json" "$RESULTS/logs/ninja.log"
fi
