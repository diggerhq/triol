#!/bin/sh
# D02 host check: comparison runner and results schema, positive and negative. No network, no Modal.
set -eu
cd "$(dirname "$0")/../.."
python3 -m unittest discover -s research/comparison/tests -t . -v
