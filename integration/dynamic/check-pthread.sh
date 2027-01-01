#!/usr/bin/env bash
# Standalone because #352 and its provider pins are outside main.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
pin=df0ba324fafafc006846b0301ab5a1733b017e21
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
git clone -q --shared --no-checkout . "$stage/pin"
git -C "$stage/pin" remote set-url origin "$(git remote get-url origin)"
git -C "$stage/pin" checkout -q "$pin" -- runtime/libc-guest
WORK="$stage/work" "$stage/pin/runtime/libc-guest/check.sh" --smoke
cd "$stage/work"
python3 -I "$here/tools/pthread.py"
