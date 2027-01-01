#!/bin/sh
# D01 checks that need no Mac: committed native records, runner negatives, holdout disclosure.
set -eu
cd "$(dirname "$0")/../.."
python3 -m unittest -v qa.external.test_runner
