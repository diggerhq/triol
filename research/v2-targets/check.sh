#!/bin/sh
# E01 test command. Usage: ./check.sh [--offline]
#   default  : unit tests and negative controls, then fetch every pinned archive
#              into $TIROL_V2_CACHE (default ~/.cache/tirol-v2-targets, never the
#              repo), verify sha256, re-inventory with both readers (ours and
#              llvm-nm/llvm-objdump) and require byte equality with inventory/.
#   --offline: unit tests and negative controls only (no network).
# Needs python3, 7-Zip with DMG support (7zz, or 7z from Debian's 7zip), tar with bzip2, llvm-nm/llvm-objdump (LLVM 19).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
command -v 7zz >/dev/null || command -v 7z >/dev/null || { echo "check.sh: missing 7-Zip (7zz or 7z)" >&2; exit 2; }
for t in python3 tar bzip2 llvm-nm llvm-objdump; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
[ "${1:-}" = "--offline" ] && exit 0
python3 -I tools/acquire.py
python3 -I tools/inventory.py
