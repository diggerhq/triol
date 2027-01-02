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

# The nested headers are pinned by the parent gitlinks.
cf="$DST/darling-corefoundation"
git -C "$cf" -c remote.origin.url=https://github.com/darlinghq/darling-corefoundation.git submodule update --init --depth 1 -- submodules/swift-corelibs-foundation
d="$DST/darling"
field() {
  python3 -I -c 'import json, sys; x=json.load(open(sys.argv[1]))["darling"][sys.argv[2]]; print(" ".join(x) if isinstance(x,list) else x)' "$HERE/candidates.json" "$1"
}
rev=$(field rev)
git init -q "$d"
git -C "$d" remote add origin "$(field repo).git"
git -C "$d" fetch -q --depth 1 origin "$rev"
git -C "$d" checkout -q FETCH_HEAD
test "$(git -C "$d" rev-parse HEAD)" = "$rev"
set --
for module in $(field modules); do set -- "$@" "src/external/$module"; done
GIT_LFS_SKIP_SMUDGE=1 git -C "$d" submodule update --init --depth 1 --jobs 8 -- "$@"
git -C "$d/src/external/IOKitUser" submodule update --init --depth 1 -- darling/submodules/IOHIDFamily darling/submodules/IOGraphics
for module in foundation corefoundation cocotron cfnetwork; do
  test "$(git -C "$d" rev-parse "HEAD:src/external/$module")" = "$(git -C "$DST/darling-$module" rev-parse HEAD)"
  cp -as "$DST/darling-$module/"* "$d/src/external/$module/"
done
