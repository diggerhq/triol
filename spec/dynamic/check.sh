#!/bin/sh
# C02 test command. Default: offline (needs python3 and cargo for A12 tplan).
# --real also fetches the A03 target outside Git and re-observes it (network, curl).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
python3 -I spec/dynamic/tests/test_dynamic.py
python3 -I spec/dynamic/tools/build.py
python3 -I spec/dynamic/tools/check.py
python3 -I spec/dynamic/tools/check.py --vectors
python3 -I spec/dynamic/tools/samples.py
if [ "${1:-}" = "--real" ]; then
    dir=${TMPDIR:-/tmp}/tirol-c02-targets
    bin=$(sh research/targets/acquire.sh jq-1.8.2-macos-arm64 "$dir")
    python3 -I spec/dynamic/tools/real.py "$bin"
fi
echo "spec/dynamic: PASS"
