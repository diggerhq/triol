#!/bin/sh
# I04 check. Offline: unit tests (rule + negative controls) and the decision
# must regenerate byte for byte from the committed inputs.
# With I02_OUT=<run.sh output> and/or I03_OUT=<sweep.sh output> (I03_DIR=<its
# tool directory> until I03 merges), also re-measure those artifacts with I02's
# and I03's own scripts and reject any number that does not reproduce.
set -eu
cd "$(dirname "$0")"
python3 -I -m unittest discover -s tests
python3 -I decide.py check
if [ -n "${I02_OUT:-}" ]; then python3 -I verify.py i02 "$I02_OUT"; fi
if [ -n "${I03_OUT:-}" ]; then python3 -I verify.py i03 "$I03_OUT" ${I03_DIR:+"$I03_DIR"}; fi
echo "I04 check: PASS"
