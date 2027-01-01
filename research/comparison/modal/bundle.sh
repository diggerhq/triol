#!/bin/sh
# Make the tar a stage unpacks at /work/repo: qa/reference (A09), research/comparison (D02) and the
# D01 corpus from D01_REF. FULL=1 bundles the whole HEAD tree instead of only qa/reference (kernel boot stage).
# (default origin/worker/D01 until D01 merges; then use main).
set -eu
OUT=$1; D01_REF=${D01_REF:-origin/worker/D01}
ROOT=$(git rev-parse --show-toplevel); T=$(mktemp -d)
cd "$ROOT"
if [ "${FULL:-0}" = 1 ]; then git archive HEAD | tar -x -C "$T"; else git archive HEAD qa/__init__.py qa/reference | tar -x -C "$T"; fi
git ls-files -co --exclude-standard research/comparison | grep -v '^research/comparison/evidence/' | tar -cf - -T - | tar -x -C "$T"
touch "$T/research/__init__.py"
git archive "$D01_REF" qa/external | tar -x -C "$T"
echo "d01_ref $D01_REF $(git rev-parse "$D01_REF")" > "$T/BUNDLE"
tar -cf "$OUT" -C "$T" . && rm -rf "$T" && sha256sum "$OUT"
