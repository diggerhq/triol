#!/bin/sh
# Full rerun: fetch the pins, generate the headers, compile every TU, and require
# the committed results to be reproduced exactly. Host only; no target code runs.
# Needs git, python3, clang (21.1.8 for byte-identical first_error text) and llvm-nm.
set -eu
cd "$(dirname "$0")"
dir=${GSC_SCRATCH:-$(mktemp -d)}
echo "scratch: $dir"
[ -d "$dir/src/libs-base" ] || sh tools/fetch.sh "$dir/src"
python3 -I tools/gen.py "$dir/src" "$dir/work" "$dir/out"
python3 -I tools/check.py gsconfig "$dir/out/GNUstepBase/GSConfig.h"
python3 -I tools/compile.py "$dir/src" "$dir/work" "$dir/out" "$dir/results" "${JOBS:-8}"
cp "$dir/out/answers.tsv" "$dir/results/"
python3 -I tools/check.py compare results "$dir/results"
./check.sh
