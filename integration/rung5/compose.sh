#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(realpath "${1:?fresh scratch directory}")
[[ "$out" != "$PWD" && "$out" != "$PWD/"* ]]
base=919d184d09f91a974b616b9be81dac6490956789
stack=eba285febce5276ae00ac5c0e0ea9f6f7b71e800 # A12-1-2
for pin in \
  6d582911cacf7c825c85480c17dd0f18e971cdf1 \
  038e3ef75f951f40b2f7c13a25d8a9408df6b50e \
  90ab96a7cde20818c79405f2f363e65d635a080b \
  4aecf164e67f9841550e4521c326388b4a1a2ef5 \
  2810da00cc41ce1ad45e866fb2bc7b5032f3d42c
do
    git merge-base --is-ancestor "$pin" "$stack"
done
mkdir "$out"
git archive "$base" kernel/{memory,traps,fpsimd} runtime/{libsystem,libsystem_kernel} spec/arm64 research/darling-userland | tar -xC "$out"
git archive "$stack" runtime/{plan,start,linker,tlv} | tar -xC "$out"
