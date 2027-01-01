#!/bin/bash
# Materialize immutable inputs without overlaying any worker tree.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:?supply an empty scratch directory}
mkdir -p "$out"
extract() {
    if ! git cat-file -e "$1^{commit}" 2>/dev/null; then
        git fetch --no-tags --depth=1 origin "$1"
    fi
    git archive "$@" | tar -xC "$out"
}
extract a099336fd5626b77f9907189a07847b04cf4aecb spec/arm64 policy runtime/libsystem runtime/libsystem_kernel runtime/libm research/v2-demand/matrix.tsv planning/tasks.json
extract 11a55a129bcd8b9455b5c0d964cffeb07ff916d7 runtime/tbd
extract f68c3c84446db38357bfa8bacf2b30060ab07f58 research/darling-l04/gaps.json
extract 20f4d7eaf8ef2b593d9cc6af6fe43fffb41209b3 runtime/swift
extract 57c9124617d92e3b81c7e5bcbf9991f5c914ee74 runtime/llvm-rt
extract af357169d3d8585817ec390da8c3783804ee28ca runtime/libpthread
extract 22f4be33a8150515243c233b4270d49c09e92fd1 runtime/objc
