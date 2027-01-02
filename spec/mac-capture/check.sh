#!/bin/sh
set -eu
cd "$(dirname "$0")"
test "$(uname -s)" = Linux
export PYTHONDONTWRITEBYTECODE=1
python3 test_capture.py
