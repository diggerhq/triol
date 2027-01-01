#!/bin/sh
# H04 check. Usage: ./check.sh [--offline]
#   --offline  unit tests, negative controls and the tirol target's blocked report (no network)
#   default    also fetch the pinned archive via E01, re-read it with both readers and
#              require inventory/textmate.json to regenerate byte-identically.
# Needs python3; the default mode also needs what research/v2-targets/check.sh needs
# (tar with bzip2, llvm-nm and llvm-objdump from LLVM 19).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
python3 -I tools/harness.py run --target tirol
[ "${1:-}" = "--offline" ] && exit 0
for t in tar bzip2 llvm-nm llvm-objdump; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
python3 -I tools/imports.py
