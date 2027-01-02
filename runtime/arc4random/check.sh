#!/bin/sh
# K10-1: host checks, then C06 guest checks under QEMU (see README.md).
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
python3 -I ref.py
sh host.sh "$out/host"
export CARGO_TARGET_DIR="$out/target"
sh ../../integration/dynamic/fixtures/build.sh "$out/images"
sh ../libsystem/build-protected.sh "$out/objects"
python3 -I guest.py "$out"
