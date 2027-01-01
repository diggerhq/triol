#!/bin/sh
# I04-1 check. Offline: unit tests (fingerprint fix, reconciliation, negative
# controls) and the committed labels must agree with the committed reports.
# With SRC=<fetch.sh DIR>/darling, also rescan every fork and fail on any change.
# Then check the I04 label map (FAIL expected until I04 adopts labels.json).
set -eu
cd "$(dirname "$0")"
python3 -I -m unittest discover -s tests
python3 -I scan.py check --map labels.json
if [ -n "${SRC:-}" ]; then python3 -I scan.py verify "$SRC"; fi
echo "I04-1 check: PASS"
