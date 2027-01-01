#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")/../.."
spi=$PWD/runtime/pthread-spi-headers
python3 -I "$spi/provenance.py"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
i03=3010a01e763a7d060eab74551c2f4cd50710477c
darwin=0eb814dc7309fa4956501889b3a7ba9f78d47ba4
pthread=1d0e5bf0589e9ec105c0aadbd53a724341f7aab9
l06=af357169d3d8585817ec390da8c3783804ee28ca
for pin in "$i03" "$darwin" "$pthread" "$l06"; do
    git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
done
git archive "$i03" research/apple-oss-userland | tar -xC "$work"
git archive "$darwin" runtime/darwin-headers runtime/libsystem_kernel/facts policy | tar -xC "$work"
git archive "$pthread" runtime/pthread-headers | tar -xC "$work"
git show "$l06:runtime/libpthread/facts/darwin-pthread.json" >"$work/l06.json"
cd "$work"
ln -s runtime/pthread-headers overlay
python3 runtime/darwin-headers/generate.py generated
# Use I03-1's exact adapter, as in #374.
sed -n '/^from pathlib/,/^PY$/p' runtime/darwin-headers/sweep.sh | sed '$d' |
    python3 - research/apple-oss-userland/sweep.py
python3 -IB "$spi/replay.py"
