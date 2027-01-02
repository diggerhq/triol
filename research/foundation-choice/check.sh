#!/bin/sh
set -eu
cd "$(dirname "$0")"
sha256sum -c results/inputs.sha256
python3 -I tools/coverage.py candidates.json results/scan.json results/build-files.tsv ../v2-demand results/coverage.json --check
python3 -I tools/decide.py candidates.json results/coverage.json results/decision.json DECISION.md --check
python3 -I tools/control.py
