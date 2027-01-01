#!/bin/sh
# Fetch N01-2 at its pin into $1/n01-2 (research/cocotron-appkit only), then
# run N01-2's own tools/fetch.sh into $1/src (its pinned upstream inputs).
# Scratch only; nothing here is committed. Fails on any pin mismatch.
set -eu
DST=${1:?usage: fetch.sh <dir>}
HERE=$(cd "$(dirname "$0")/.." && pwd)
p() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["n01_2"][sys.argv[2]])' "$HERE/pins.json" "$1"; }
repo=$(p repo); rev=$(p rev); path=$(p path)
mkdir -p "$DST"
g="$DST/n01-2.git"
[ -d "$g" ] || git init -q --bare "$g"
if ! git -C "$g" cat-file -e "$rev^{commit}" 2>/dev/null; then
  for t in 1 2 3; do git -C "$g" fetch -q --depth 1 "$repo" "$rev" && break; sleep 5; done
fi
[ "$(git -C "$g" rev-parse "$rev^{commit}")" = "$rev" ] || { echo "PIN MISMATCH n01-2" >&2; exit 1; }
rm -rf "$DST/n01-2"; mkdir -p "$DST/n01-2"
git -C "$g" archive "$rev" "$path" | tar -x -C "$DST/n01-2"
echo "n01-2 $rev"
sh "$DST/n01-2/$path/tools/fetch.sh" "$DST/src"
