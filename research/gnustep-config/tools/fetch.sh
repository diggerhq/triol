#!/bin/sh
# Fetch the pinned inputs into $1/<name> with N01's method (shallow fetch of the
# pinned ref, HEAD must equal the pin). Nothing fetched is committed.
set -eu
DST=${1:?usage: fetch.sh <dir>}
HERE=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$DST"
python3 -I - "$HERE/pins.json" <<'PY' | while read -r name url ref rev; do
import json, sys
c = json.load(open(sys.argv[1]))
print("objc4", c["objc4"]["repo"], c["objc4"]["ref"], c["objc4"]["rev"])
for k, r in c["repos"].items():
    print(k, r["repo"], r["ref"], r["rev"])
PY
  d="$DST/$name"
  [ -d "$d/.git" ] || git init -q "$d"
  if [ "$(git -C "$d" rev-parse -q --verify HEAD 2>/dev/null)" != "$rev" ]; then
    for t in 1 2 3; do git -C "$d" fetch -q --depth 1 "$url" "$ref" && break; sleep 5; done
    git -C "$d" checkout -q FETCH_HEAD
  fi
  got=$(git -C "$d" rev-parse HEAD)
  [ "$got" = "$rev" ] || { echo "PIN MISMATCH $name: $got != $rev"; exit 1; }
  echo "$name $rev"
done
# Darling's open libc/SDK headers: the same compile environment N01 used.
field() {
  python3 -I -c 'import json, sys; x=json.load(open(sys.argv[1]))["darling"][sys.argv[2]]; print(" ".join(x) if isinstance(x,list) else x)' "$HERE/pins.json" "$1"
}
d="$DST/darling"; rev=$(field rev)
if [ "$(git -C "$d" rev-parse -q --verify HEAD 2>/dev/null)" != "$rev" ]; then
  git init -q "$d"
  git -C "$d" remote add origin "$(field repo).git" 2>/dev/null || true
  git -C "$d" fetch -q --depth 1 origin "$rev"
  git -C "$d" checkout -q FETCH_HEAD
  set --
  for module in $(field modules); do set -- "$@" "src/external/$module"; done
  GIT_LFS_SKIP_SMUDGE=1 git -C "$d" submodule update --init --depth 1 --jobs 8 -- "$@"
  git -C "$d/src/external/IOKitUser" submodule update --init --depth 1 -- darling/submodules/IOHIDFamily darling/submodules/IOGraphics
fi
test "$(git -C "$d" rev-parse HEAD)" = "$rev"
echo "darling $rev"
