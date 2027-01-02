#!/usr/bin/env bash
# Re-import the pinned xkeyboard-config subset the X04 layouts use (I01 pipeline).
#   tools/import_xkc.sh [CLONE]
# CLONE: a clone of the spec's url (fetched into a temp dir when omitted). The subset is
# COPYING plus the keycode and symbol files xkbgen.py reads; check.sh fails when the layouts
# start to need a file outside it or the tree holds a file they do not use.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
root=$(cd "$here/../.." && pwd)
spec=$here/imports/xkeyboard-config.json
rev=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["revision"])' "$spec")
url=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["url"])' "$spec")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
clone=${1:-$tmp/clone}
[ -d "$clone/.git" ] || git clone -q "$url" "$clone"
git -C "$clone" -c advice.detachedHead=false checkout -q "$rev"
files="COPYING keycodes/evdev keycodes/aliases
symbols/pc symbols/us symbols/jp symbols/latin symbols/keypad symbols/kpdl symbols/level3
symbols/srvr_ctrl symbols/macintosh_vndr/us symbols/macintosh_vndr/de symbols/macintosh_vndr/jp"
for f in $files; do
    mkdir -p "$tmp/src/$(dirname "$f")"
    cp "$clone/$f" "$tmp/src/$f"
done
rm -rf "$here/third_party/xkeyboard-config"
(cd "$root" && python3 policy/imports/imports.py import "desktop/input/imports/xkeyboard-config.json" \
    --source "$tmp/src" --dest desktop/input/third_party/xkeyboard-config)
