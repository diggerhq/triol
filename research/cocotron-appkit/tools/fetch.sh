#!/bin/sh
# Fetch the pinned inputs into $1 (scratch, never committed):
#   objc4 (public headers, R01 stand-in), darling-{foundation,corefoundation,cfnetwork,cocotron}
#   and Darling itself with the submodules that provide its open header tree.
# Fails on any pin mismatch.
set -eu
DST=${1:?usage: fetch.sh <dir>}
HERE=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$DST"
pin() { python3 -I -c 'import json,sys; c=json.load(open(sys.argv[1])); print(" ".join(c[sys.argv[2]][sys.argv[3]]) if sys.argv[3]=="modules" else (c[sys.argv[2]].get(sys.argv[3]) if sys.argv[2]!="repos" else ""))' "$HERE/pins.json" "$1" "$2"; }
get() { # name url ref rev
  d="$DST/$1"
  [ -d "$d/.git" ] || git init -q "$d"
  if [ "$(git -C "$d" rev-parse -q --verify HEAD 2>/dev/null || true)" != "$4" ]; then
    for t in 1 2 3; do git -C "$d" fetch -q --depth 1 "$2" "$3" && break; sleep 5; done
    git -C "$d" checkout -q FETCH_HEAD
  fi
  [ "$(git -C "$d" rev-parse HEAD)" = "$4" ] || { echo "PIN MISMATCH $1" >&2; exit 1; }
  echo "$1 $4"
}
python3 -I -c '
import json,sys; c=json.load(open(sys.argv[1]))
print("objc4", c["objc4"]["repo"], c["objc4"]["ref"], c["objc4"]["rev"])
for k,r in c["repos"].items(): print(k, r["repo"], r["ref"], r["rev"])' "$HERE/pins.json" > "$DST/.pins"
while read -r n u r v; do get "$n" "$u" "$r" "$v"; done < "$DST/.pins"
git -C "$DST/darling-corefoundation" -c remote.origin.url=https://github.com/darlinghq/darling-corefoundation.git \
  submodule update --init --depth 1 -- submodules/swift-corelibs-foundation
d="$DST/darling"
rev=$(pin darling rev); url=$(pin darling repo)
get darling "$url.git" "$rev" "$rev"
set --
for m in $(pin darling modules); do set -- "$@" "src/external/$m"; done
git -C "$d" config remote.origin.url "$url.git"
GIT_LFS_SKIP_SMUDGE=1 git -C "$d" submodule update --init --depth 1 --jobs 8 -- "$@"
git -C "$d/src/external/IOKitUser" submodule update --init --depth 1 -- darling/submodules/IOHIDFamily darling/submodules/IOGraphics
for m in foundation corefoundation cocotron cfnetwork; do
  test "$(git -C "$d" rev-parse "HEAD:src/external/$m")" = "$(git -C "$DST/darling-$m" rev-parse HEAD)"
  rm -rf "$d/src/external/$m"; ln -s "$DST/darling-$m" "$d/src/external/$m"
done
echo fetched
