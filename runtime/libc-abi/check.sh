#!/usr/bin/env bash
# L05-2: build the SDK-free probe against the reference headers, grade it, run
# the negative controls. Needs clang/LLVM 19 (any host) and Python 3.
set -euo pipefail
cd "$(dirname "$0")"
clang=${CLANG:-clang}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$clang" --version | head -1
"$clang" --target=arm64-apple-macos11 -nostdinc -isystem ref-include -S -emit-llvm -O0 \
    -o "$tmp/probe.ll" probe/probe.c
python3 -I tools/extract.py ir "$tmp/probe.ll" --label host-ref-include > "$tmp/host.json"
python3 -I tools/check.py "$tmp/host.json"
PATH="$(dirname "$(command -v "$clang")"):$PATH" python3 -I tests/test_check.py
