#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?supply a new output directory}
mkdir -p "$out"
out=$(cd "$out" && pwd)
# The upstream builder removes intermediate objects. Give it an empty directory.
[ -z "$(ls -A "$out")" ] || { echo "expected empty output directory" >&2; exit 1; }
unset C06_START
C06_NO_MALFORM=1 sh "$here/../dynamic/fixtures/build.sh" "$out"
python3 -I "$here/fixtures.py" "$out"
python3 -I "$here/check.py" "$out"
