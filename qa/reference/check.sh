#!/bin/sh
# A09 self-test: build the probes, capture every case twice and run the negative controls.
set -eu
cd "$(dirname "$0")/../.."
python3 -m unittest -v qa.reference.test_harness
