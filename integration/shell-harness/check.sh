#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -B test_harness.py
if [ "${1:-}" = --qemu ]; then
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    ./build.sh "$work"
    python3 -B harness.py boot "$work/target/aarch64-unknown-none-softfloat/debug/tirol-raw" "$work/run.cast"
    python3 -B harness.py admit "$work/ledger" "$work/run.cast"
fi
