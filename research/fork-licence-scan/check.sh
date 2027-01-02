#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -IB audit.py
python3 -IB test_controls.py
