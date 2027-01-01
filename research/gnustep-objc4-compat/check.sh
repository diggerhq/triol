#!/bin/sh
# Offline checks (CI): gaps, patches (LGPL header, strict hunks, cast table),
# prefix-header markers, committed results, and unit tests with negative cases.
# Needs python3 only. The compile itself is reproduce.sh.
set -eu
cd "$(dirname "$0")"
python3 -I tools/layer.py offline
python3 -I tests/test_layer.py -v
