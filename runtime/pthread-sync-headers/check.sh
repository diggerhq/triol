#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pthread=1d0e5bf0589e9ec105c0aadbd53a724341f7aab9
l06=af357169d3d8585817ec390da8c3783804ee28ca
git archive "$pthread" runtime/pthread-headers | tar -xC "$work"
git archive "$l06" runtime/libpthread/{include,src/internal.h} | tar -xC "$work"
i03=3010a01e763a7d060eab74551c2f4cd50710477c
headers=0eb814dc7309fa4956501889b3a7ba9f78d47ba4
git archive "$i03" research/apple-oss-userland | tar -xf - -C "$work"
git archive "$headers" runtime/darwin-headers runtime/libsystem_kernel/facts policy | tar -xf - -C "$work"
git show "$l06:runtime/libpthread/facts/darwin-pthread.json" >"$work/l06.json"
mv "$work/runtime/pthread-headers" "$work/overlay"
cp -R runtime/pthread-sync-headers "$work/sync"
cd "$work"
python3 runtime/darwin-headers/generate.py generated
# Execute only the pinned I03-1 compiler adapter on the scratch I03 launcher.
sed -n '/^from pathlib/,/^PY$/p' runtime/darwin-headers/sweep.sh | sed '$d' |
    python3 - research/apple-oss-userland/sweep.py
python3 -I sync/check.py
