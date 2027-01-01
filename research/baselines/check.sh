#!/bin/sh
# A10 host check: classifier vectors (positive + negative) and the capture tool. No network, no QEMU.
set -eu
cd "$(dirname "$0")"
exec python3 -m unittest discover -s tests -v
