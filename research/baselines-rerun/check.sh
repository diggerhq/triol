#!/bin/sh
# A10-R host check: prompt-marker vectors (positive + negative), LF framing, live tsrun stops. No network, no QEMU.
set -eu
cd "$(dirname "$0")"
exec python3 -m unittest discover -s tests -v
