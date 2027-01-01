#!/bin/bash
# Public-only integration experiment. Do not alter the checked-out tree.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
extract() { git archive "$@" | tar -x -C "$tmp"; }
extract e317cdd4e5c1aa494d4785969632cc1c7d2cb303
extract 49a6036bf38cb617cd753d7ba3ebcb1deced2ed5 kernel/codesign/src kernel/codesign/Cargo.toml
cd "$tmp"
git apply "$here/runtime.patch"
# Mutation sandbox checks the untouched baseline and a deliberate compiler failure.
MUTATE=1 bash runtime/linker/check.sh
bash runtime/start/check.sh
bash integration/dynamic/check.sh
# Diagnostic changes are separate and only applied after the original guest passes.
git apply "$here/task-guest.patch"
export TIROL_C06_FIXTURES="$tmp/images"
sh integration/signatures/build.sh "$TIROL_C06_FIXTURES"
python3 -I integration/dynamic/tools/malform.py images/libc06.dylib images/libc06-badfixup.dylib
cp images/c06prog.signed images/c06prog
cargo build --manifest-path integration/dynamic/kernel/Cargo.toml --locked --offline \
    --features diag --target aarch64-unknown-none-softfloat
python3 -I "$here/lifetime.py"
