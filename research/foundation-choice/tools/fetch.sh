#!/bin/sh
# Clone every pinned candidate (and Apple objc4) into $1/<name> at its pinned
# commit. Fails when a fetched HEAD differs from the pin. Nothing is committed.
set -eu
DST=${1:?usage: fetch.sh <dir>}
HERE=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$DST"
python3 -I - "$HERE/candidates.json" <<'PY' | while read -r name url ref rev; do
import json, sys
c = json.load(open(sys.argv[1]))
print("objc4", c["objc4"]["repo"], c["objc4"]["ref"], c["objc4"]["rev"])
for k, r in c["repos"].items():
    print(k, r["repo"], r["ref"], r["rev"])
PY
  d="$DST/$name"
  if [ ! -d "$d/.git" ]; then git init -q "$d"; fi
  if [ "$(git -C "$d" rev-parse -q --verify HEAD 2>/dev/null)" != "$rev" ]; then
    for t in 1 2 3; do git -C "$d" fetch -q --depth 1 "$url" "$ref" && break; sleep 5; done
    git -C "$d" checkout -q FETCH_HEAD
  fi
  got=$(git -C "$d" rev-parse HEAD)
  [ "$got" = "$rev" ] || { echo "PIN MISMATCH $name: $got != $rev"; exit 1; }
  echo "$name $rev"
done
