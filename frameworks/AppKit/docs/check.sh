#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustfmt --edition 2021 --check src/lib.rs tests/replay.rs
rustc --edition 2021 -Dwarnings --crate-name u08 --crate-type lib src/lib.rs -o "$out/libu08.rlib"
rustc --edition 2021 -Dwarnings --test tests/replay.rs --extern u08="$out/libu08.rlib" -o "$out/replay"
"$out/replay" --test-threads=1
