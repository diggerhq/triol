#!/bin/sh
# C01 Linux check: committed native evidence, comparison and negative controls. No Mac needed.
set -eu
cd "$(dirname "$0")"
PY=${PYTHON:-python3}
$PY native.py verify
$PY -m unittest -v test_native
