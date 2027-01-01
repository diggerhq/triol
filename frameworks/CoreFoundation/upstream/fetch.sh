#!/bin/sh
# Fetch the pinned upstream CoreFoundation into $1 (default build/upstream)
# and verify the content digest of Sources/CoreFoundation + LICENSE.
# Nothing upstream is committed to this repository.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dst=${1:-$here/../build/upstream}
pin=$here/pin.json
val() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$pin" "$1"; }
repo=$(val repo); commit=$(val commit); want=$(val tree_sha256)
if [ ! -d "$dst/.git" ]; then
  mkdir -p "$dst"
  git -C "$dst" init -q
  git -C "$dst" remote add origin "$repo"
fi
if [ "$(git -C "$dst" rev-parse -q --verify HEAD 2>/dev/null || true)" != "$commit" ]; then
  git -C "$dst" fetch -q --depth 1 origin "$commit"
  git -C "$dst" checkout -q --detach "$commit"
fi
got=$(python3 -I "$here/../tools/tree_digest.py" "$dst" Sources/CoreFoundation LICENSE)
if [ "$got" != "$want" ]; then
  echo "R03 upstream digest mismatch: want $want got $got" >&2
  exit 1
fi
echo "R03 upstream ok $commit $got"
