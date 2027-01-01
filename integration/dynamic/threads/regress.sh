#!/usr/bin/env bash
# Also exercise the regular C05 launch path with the threaded adapter.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../.."
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
git archive HEAD | tar -x -C "$stage"
cd "$stage"
touch .c0611-stage
python3 -IB "$here/stage.py"
integration/dynamic/check.sh
