#!/bin/sh
# Host-only check for qa/reference-gui (E02). Python 3 standard library only; runs on Linux.
# Drives the harness against the fake probe (test configuration only): two captures match under
# the E03 comparator, a capture with one click skipped differs at the next checkpoint.
set -eu
cd "$(dirname "$0")/../.."
python3 -m qa.visual.inputscript check qa/reference-gui/scripts/standin.json
PYTHONDONTWRITEBYTECODE=1 python3 qa/reference-gui/test_gui.py -v
