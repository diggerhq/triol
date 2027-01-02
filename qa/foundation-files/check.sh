#!/bin/sh
set -eu
cd "$(dirname "$0")"
pin=38c74c2dbc01c27262766b6b21fb1fa8eb2dede5
src=frameworks/Foundation/files/src
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
if ! git cat-file -e "$pin^{commit}" 2>/dev/null; then
    git fetch --no-tags origin "$pin"
fi
echo "N04 $pin"
for file in lib.rs defaults.rs; do
    git show "$pin:$src/$file" > "$out/$file"
done
rustc --edition=2021 -Dwarnings --crate-type lib --crate-name files "$out/lib.rs" -o "$out/libfiles.rlib"
if [ "${1:-}" = --probe ]; then
    rustc --edition=2021 --crate-type lib missing.rs --extern files="$out/libfiles.rlib" -o "$out/probe.rlib"
    exit 0
fi
rustc --edition=2021 -Dwarnings --test host.rs --extern files="$out/libfiles.rlib" -o "$out/host"
FIXTURE="$out/tree" "$out/host" --test-threads=1
echo "UNSUPPORTED on N04: native references, standardization, metadata, transfers, Cocoa errors, enumeration"
FOLLOW_MUTANT=0 python3 -I model.py
if FOLLOW_MUTANT=1 python3 -I model.py >"$out/mutant" 2>&1; then
    echo 'follow-symlink mutant survived' >&2
    exit 1
fi
grep -F "FAIL: test_vectors" "$out/mutant" | grep -F "vector='skip_packages_no_follow'"
grep -F "AssertionError: 'alias/leak' unexpectedly found" "$out/mutant"
echo "MODEL mutant rejected"
