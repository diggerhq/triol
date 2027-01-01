#!/bin/sh
# Offline checks (CI): answer table, committed results, negative controls. Needs python3 and clang.
set -eu
cd "$(dirname "$0")"
python3 -I tools/check.py
python3 -I tests/test_check.py -v
