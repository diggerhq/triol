#!/bin/sh
# fetch.sh PIN DST: fetch the pinned commit of PIN's repo into DST and verify
# the content digest of PIN's digest_paths. Nothing upstream is committed here.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
pin=$1 dst=$2
val() { python3 -I -c 'import json,sys; v=json.load(open(sys.argv[1]))[sys.argv[2]]; print(" ".join(v) if isinstance(v, list) else v)' "$pin" "$1"; }
repo=$(val repo); commit=$(val commit); want=$(val tree_sha256); paths=$(val digest_paths)
if [ ! -d "$dst/.git" ]; then
  mkdir -p "$dst"
  git -C "$dst" init -q
  git -C "$dst" remote add origin "$repo"
fi
if [ "$(git -C "$dst" rev-parse -q --verify HEAD 2>/dev/null || true)" != "$commit" ]; then
  git -C "$dst" fetch -q --depth 1 origin "$commit"
  git -C "$dst" -c advice.detachedHead=false checkout -q --detach "$commit"
fi
# shellcheck disable=SC2086
got=$(python3 -I "$here/../tools/tree_digest.py" "$dst" $paths)
if [ "$got" != "$want" ]; then
  echo "R03 upstream digest mismatch ($(val name)): want $want got $got" >&2
  exit 1
fi
echo "R03 upstream ok $(val name) $commit $got"
