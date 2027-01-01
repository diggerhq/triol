#!/bin/sh
set -eu
cd "$(dirname "$0")"
dir=$(mktemp -d)
echo "Scratch and compiler evidence in $dir"
unset N01_ONLY
sh tools/fetch.sh "$dir/src"
python3 -I tools/scan.py candidates.json "$dir/src" ../v2-demand "$dir/scan.json"
python3 -I tools/compile.py candidates.json "$dir/src" "$dir/src/darling" "$dir/work" "$dir/build.json" "${JOBS:-8}"
python3 -I tools/reduce.py "$dir/build.json" ../v2-demand "$dir/build-files.tsv"
cmp results/scan.json "$dir/scan.json"
cmp results/build-files.tsv "$dir/build-files.tsv"
./check.sh
