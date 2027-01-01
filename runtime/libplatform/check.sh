#!/bin/sh
# L06-1 check: build, inspect, resolve, host vectors and mutants (qemu-aarch64), and
# the C06 guest run with the core archive in a temporary C04 provider.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_DIR="$out/target"
sh ../../integration/dynamic/fixtures/build.sh "$out/images"
sh ../libsystem/build-protected.sh "$out/objects"
python3 -I tools/check.py --out "$out/build" --guest "$out"
