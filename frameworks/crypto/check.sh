#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
ulimit -c 0
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
for name in CommonCrypto boringssl; do
    python3 ../../policy/imports/imports.py --root "$w" import "$name.json"
    python3 - "$w/third_party/$name/PROVENANCE.json" "$name.json" <<'PY'
import json, sys
got, spec = [json.load(open(p)) for p in sys.argv[1:]]
assert got["import"]["tree_sha256"] == spec["tree_sha256"]
PY
done
mkdir "$w/api"
ln -s "$w/third_party/CommonCrypto/include" "$w/api/CommonCrypto"
b="$w/third_party/boringssl"
cmake -GNinja -S "$b" -B "$w/build" -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release
cmake --build "$w/build" --target crypto ssl --parallel "${JOBS:-4}"
tests/run.sh "$w"
