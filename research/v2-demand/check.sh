#!/bin/sh
# E04 test command. Usage: ./check.sh [--offline]
#   --offline: unit tests on a synthetic corpus plus consistency of the
#              committed matrix (no network, no E01 data).
#   default  : also fetch E01's pinned archives, regenerate E01's symbol-level
#              detail, then
#                1. rebuild the matrix and require byte equality (DRIFT)
#                2. positive: recount every app's binds with llvm-objdump
#                   --dyld-info straight from the archives; every cell agrees
#                3. negative: drop each app in turn; exactly its counts move
#                4. the recount notices a matrix missing one app
# Reads E01 (research/v2-targets) and its cache ($TIROL_V2_CACHE).
# Needs python3, 7-Zip (7zz or 7z), tar with bzip2, LLVM 19 llvm-nm/llvm-objdump.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
cd "$here"
[ -d /usr/lib/llvm-19/bin ] && PATH="/usr/lib/llvm-19/bin:$PATH"
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
[ "${1:-}" = "--offline" ] && exit 0

for t in tar bzip2 llvm-nm llvm-objdump; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

e01="$repo/research/v2-targets"
[ -f "$e01/corpus.json" ] || { echo "check.sh: E01 corpus missing at research/v2-targets" >&2; exit 2; }
(cd "$e01" && python3 -I tools/acquire.py && python3 -I tools/inventory.py --out "$work/detail")

python3 -I tools/demand.py --e01 "$e01" --detail "$work/detail" --check
python3 -I tools/recount.py --e01 "$e01"
python3 -I tools/control.py --e01 "$e01" --detail "$work/detail"
# The recount must notice a wrong matrix: recount without one app.
if python3 -I tools/recount.py --e01 "$e01" --exclude finicky > "$work/neg.log"; then
  echo "check.sh: recount accepted a matrix that includes an app it did not count" >&2; exit 1
fi
grep -m1 '^MISMATCH' "$work/neg.log"
tail -n1 "$work/neg.log"
echo "E04 OK"
