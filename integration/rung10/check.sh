#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
sh integration/rung10/tests/build.sh "$out"
python3 -B -m integration.rung10.tests.controls "$out"
