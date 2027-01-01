#!/bin/sh
# Lawful acquisition recipe: fetch a vendor artifact named in manifests/ into a
# directory outside Git and verify its SHA-256. Never commit the result.
# Usage: acquire.sh MANIFEST_ID DEST_DIR
set -eu
here=$(cd "$(dirname "$0")" && pwd)
id=${1:?manifest id}; dest=${2:?destination dir}
man="$here/manifests/$id.json"
[ -f "$man" ] || { echo "no manifest $man" >&2; exit 64; }
case "$(cd "$(dirname "$dest")" 2>/dev/null && pwd)/" in "$here"/*) echo "refusing to download inside research/targets" >&2; exit 64;; esac
url=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["artifact"]["download_url"])' "$man")
sum=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["artifact"]["sha256"])' "$man")
name=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["artifact"]["name"])' "$man")
mkdir -p "$dest"
out="$dest/$name"
if [ ! -f "$out" ]; then curl -fsSL --retry 3 -o "$out.part" "$url"; mv "$out.part" "$out"; fi
got=$(sha256sum "$out" | cut -d' ' -f1)
if [ "$got" != "$sum" ]; then echo "DIGEST MISMATCH $out: got $got want $sum" >&2; exit 1; fi
echo "$out"
