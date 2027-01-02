#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Build in new scratch trees only, without modifying the source checkout.
set -euo pipefail
out=$(realpath "$1")
root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
base=a86bc52506b06e91569aea69a50cafddfe2b1bc0
repeat=5dc96bd4400a3420469e84abb3c1d5b78cf9b30d
mkdir "$out"
cd "$root"
for tree in stock repeat; do
    mkdir "$out/$tree" "$out/$tree-kernel"
    git archive "$base" | tar -x -C "$out/$tree"
done
git diff "$repeat^" "$repeat" -- desktop/compositor/src/scene.rs \
    runtime/start/fixtures/xrgb.{c,h} runtime/start/harness/{display,unix}.rs |
    git -C "$out/repeat" apply -
# Preserve newer worker and display-input options alongside #674.
h="$out/repeat/runtime/start/harness"
sed -i '/^\[features\]$/a repeat-display = ["display"]' "$h/Cargo.toml"
sed -i '/^cargo build /i if [ "${C05_REPEAT:-0}" = 1 ]; then set -- "$@" --features repeat-display; fi' "$h/build.sh"
export C05_WORKER=1 C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_SAMPLE_FILES=1
C05_REPEAT=0 sh "$out/stock/runtime/start/harness/build.sh" "$out/stock-kernel"
C05_REPEAT=1 sh "$h/build.sh" "$out/repeat-kernel"
cargo build --locked --manifest-path "$out/stock/runtime/start/Cargo.toml" --bin tstart
