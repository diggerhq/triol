#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=$(realpath "${1:?pass a fresh scratch directory outside the checkout}")
base=0e16b9dbab7f3cda154d8026b98f86ae644a13a7
start=6d582911cacf7c825c85480c17dd0f18e971cdf1
start_child=4aecf164e67f9841550e4521c326388b4a1a2ef5
link=038e3ef75f951f40b2f7c13a25d8a9408df6b50e
link_child=90ab96a7cde20818c79405f2f363e65d635a080b
plan=dc336a851f50b54504cca2dae0187a8f04b72d47
evaluation=b2509fa646632401e9e3534d1b7e2b318a88df4b
[[ $out != "$PWD" && $out != "$PWD/"* ]]
mkdir "$out"
archive() { git archive "$@" | tar -x -C "$out"; }
archive "$base" kernel/{memory,traps,fpsimd} runtime/libsystem_kernel runtime/libsystem spec/arm64 research/targets qa/external/cases
archive "$evaluation" research/darling-userland
archive "$plan" runtime/plan
for pair in "$start $start_child runtime/start" "$link $link_child runtime/linker"; do
    read -r parent child path <<<"$pair"
    git merge-base --is-ancestor "$parent" "$child"
    archive "$parent" "$path"
    archive "$child" "$path"
done
for variant in no-start no-link; do
    mkdir "$out/$variant"
    cp -r "$out/kernel" "$out/$variant/"
    mkdir "$out/$variant/runtime"
    cp -r "$out/runtime/plan" "$out/$variant/runtime/"
    if [[ $variant == no-start ]]; then
        cp -r "$out/runtime/linker" "$out/$variant/runtime/"
        git archive "$base" runtime/start | tar -x -C "$out/$variant"
    else
        cp -r "$out/runtime/start" "$out/$variant/runtime/"
        git archive "$base" runtime/linker | tar -x -C "$out/$variant"
    fi
done
cp "$here"/{run.sh,measure.py,boundary.py} "$out/"
if [[ -n ${JQ_DIR:-} ]]; then
    cp "$JQ_DIR/jq-macos-arm64" "$out/"
fi
"$out/research/targets/acquire.sh" jq-1.8.2-macos-arm64 "$out"
if [[ ${COMPOSE_ONLY:-0} == 1 ]]; then exit 0; fi
build=${BUILD:-$out/darling/build}
if [[ ! -d $build ]]; then
    [[ -z ${BUILD:-} ]] || exit 1
    "$out/research/darling-userland/run.sh" "$out/darling"
fi
"$out/run.sh" "$build"
