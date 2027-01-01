#!/bin/sh
# Host-only check for qa/runner (A08). Run from the repository root.
set -eu
python3 -m unittest -v qa.runner.test_t0 qa.runner.test_boot
python3 -m qa.runner.t0 replay qa/runner/vectors/records/*.json qa/runner/evidence/*.json
