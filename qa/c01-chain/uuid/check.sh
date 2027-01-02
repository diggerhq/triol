#!/bin/sh
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
revision=$(git rev-parse HEAD)
git -C ../../.. archive "$revision" runtime/linker runtime/plan kernel/codesign kernel/memory > "$tmp/src.tar"
tar -xf "$tmp/src.tar" -C "$tmp"
cp uuid.rs "$tmp/runtime/linker/tests/"
python3 -B check.py "$tmp" "$revision"
