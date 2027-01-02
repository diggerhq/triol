#!/bin/sh
# L03 test command. Usage: ./check.sh [--quick]
#   plan drift check, then build the tree outside Git and run the host checks
#   (tests/check_layout.py): every corpus app binds, G6 binds, second reader,
#   stub shape, drop/weak/structure negative controls, provider, reproducible build.
#   With TIROL_E01_DETAIL=DIR (E01 detail from research/v2-targets, see README) it
#   first re-derives vectors/versions.json and vectors/weak.tsv and fails on drift.
# Needs python3, clang and ld64.lld (LLVM 19), llvm-objdump, llvm-nm.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
for t in python3 clang ld64.lld llvm-objdump llvm-nm; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
if [ -n "${TIROL_E01_DETAIL:-}" ]; then
  python3 -I tools/versions.py --detail "$TIROL_E01_DETAIL" --check
fi
python3 -I tools/layout.py plan --check
work=${TIROL_L03_WORK:-${TMPDIR:-/tmp}/tirol-l03}
rm -rf "$work"
python3 -I tests/check_layout.py "$work" "$@"
