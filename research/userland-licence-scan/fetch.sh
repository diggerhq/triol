#!/bin/sh
# Fetch the sources scan.py reads: Darling at the revision in forks.json and every
# submodule fork at its pinned commit (shallow, verified). Network, no build.
#   ./fetch.sh DIR        -> DIR/darling, then: python3 -I scan.py verify DIR/darling
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=${1:?usage: fetch.sh DIR}
mkdir -p "$dir"
fetch() {  # DEST URL REV
  [ -e "$1/.git" ] && return 0
  rm -rf "$1"
  git init -q "$1"
  git -C "$1" fetch -q --depth 1 "$2" "$3"
  git -C "$1" -c advice.detachedHead=false checkout -q FETCH_HEAD
  test "$(git -C "$1" rev-parse HEAD)" = "$3"
  echo "fetched ${1#"$dir/"} $3"
}
python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
print("darling", d["darling"]["url"], d["darling"]["revision"])
for f in d["forks"]:
    if f["kind"] == "submodule":
        print("darling/" + f["path"], f["url"], f["revision"])
' "$here/forks.json" | while read -r dest url rev; do fetch "$dir/$dest" "$url" "$rev"; done
echo "fetch: $dir/darling"
