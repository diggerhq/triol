#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_DIR="$out/target"
sh ../../integration/dynamic/fixtures/build.sh "$out/images"
sh ../libsystem/build-protected.sh "$out/objects"
python3 -I guest.py "$out"
