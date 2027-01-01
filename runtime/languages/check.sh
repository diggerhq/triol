#!/bin/sh
# F08 check. Run from anywhere: runtime/languages/check.sh
# Needs python3, curl, tar, cargo (Rust 1.90.0), llvm-objdump (LLVM 19 pinned the report).
# Fetches the pinned Go release archive (sha256-checked) unless go1.27.4 is already on PATH
# or in $F08_GOROOT. Build products go to runtime/languages/build/ (git-ignored).
set -eu
cd "$(dirname "$0")"
python3 -I tools/check.py --out build
python3 -I tests/negatives.py build
echo "CHECK PASS: F08"
