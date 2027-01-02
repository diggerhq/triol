#!/usr/bin/env bash
# L13 checks. Usage: runtime/copyfile/check.sh [out-dir]   (from anywhere)
# fmt, clippy, the test vector regenerated and compared, host tests over K05, the no-excl and
# no-sort negative controls (the EEXIST test and the pack-vector test must fail), and a syntax
# check of the Mac probe.
# Needs rustup 1.90.0 with clippy and rustfmt, python3 and a C compiler (cc).
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=${1:-build/l13-evidence}
D=runtime/copyfile
M=$D/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/l13 -- -D warnings
cargo clippy $F --manifest-path $M --no-default-features --target-dir build/l13-core -- -D warnings
echo "== vector: tools/vector.py must reproduce vectors/pack.json"
python3 -I $D/tools/vector.py > "$OUT/pack.json"
cmp "$OUT/pack.json" $D/vectors/pack.json
sha256sum $D/vectors/pack.json $D/vectors/tirol.out
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/l13 2>&1 | tee "$OUT/test.log"
neg() { # feature, tests that must fail
    local feat=$1; shift
    echo "== negative control: $feat must fail $*"
    if cargo test $F --manifest-path $M --target-dir build/l13-$feat --features "$feat" --test copyfile \
        > "$OUT/neg-$feat.log" 2>&1; then
        echo "CHECK FAIL: tests pass with $feat"; exit 1
    fi
    for t in "$@"; do
        grep -q "^test $t ... FAILED" "$OUT/neg-$feat.log" || { echo "CHECK FAIL: $t did not fail"; exit 1; }
    done
    echo "negative control failed as required"
}
neg no-excl excl_onto_existing_fails_eexist probe_lines
neg no-sort pack_matches_vector probe_lines
echo "== Mac probe syntax (Linux shim)"
cc -std=c11 -D_DEFAULT_SOURCE -D_POSIX_C_SOURCE=200809L -Wall -Wextra -Werror -fsyntax-only \
    -I$D/tools $D/tools/probe.c
echo "CHECK PASS"
