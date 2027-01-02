#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
export TMPDIR=$stage
python3 -IB probe.py "$stage"
if [[ ${1:-} == --controls ]]; then exit 0; fi
# C06-1 stages #352 and L06 with git clone --shared. Keep its entire
# checkout disposable, including the worktree used to stage the fixtures.
git clone -q --shared -n "$(git rev-parse --show-toplevel)" "$stage/c06"
git -C "$stage/c06" remote set-url origin "$(git remote get-url origin)"
cd "$stage/c06"
git checkout -q "$(python3 -c 'import json; print(json.load(open("../vector.json"))["pins"]["370"])')" -- integration/dynamic
integration/dynamic/check-pthread.sh | tee ../pthread.log
grep -F "workq (" ../pthread.log | grep -F 'T0 UNSUPPORTED 1 workq_stack'
echo 'BLOCKED before Swift guest launch: L16-1 removes SPI, C06-1 lacks worker stacks' >&2
exit 2
