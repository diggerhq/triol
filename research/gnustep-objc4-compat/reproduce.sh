#!/bin/sh
# Full N01-1-1 check: fetch N01-1's pinned inputs, generate its headers, compile
# NSObject.m, NSArray.m and NSDictionary.m through the layer (positive) and with
# each fix dropped (negative controls), audit every IMP cast, and require the
# committed results to be reproduced (byte for byte under clang 21.1.8, the
# same ok/fail per control and TU under another clang, such as CI's Debian one).
# Host only; no target code runs. Needs git, python3, clang and network.
#   GSC_SCRATCH=/tmp/gsc ./reproduce.sh      reuse a fetched scratch dir
#   GSC_CONFIG=<dir>                         N01-1's research/gnustep-config
set -eu
cd "$(dirname "$0")"
dir=${GSC_SCRATCH:-$(mktemp -d)}
echo "scratch: $dir"
gsc=${GSC_CONFIG:-}
if [ -z "$gsc" ] && [ -f ../gnustep-config/tools/compile.py ]; then gsc=$(cd ../gnustep-config && pwd); fi
if [ -z "$gsc" ]; then
  # Stub until N01-1 (#315) lands: its tree at the pinned commit, read-only.
  rev=$(python3 -I -c 'import json; print(json.load(open("layer.json"))["n01_1"]["rev"])')
  git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch -q origin "$rev" || git fetch -q origin worker/N01-1
  rm -rf "$dir/n01-1" && mkdir -p "$dir/n01-1"
  git -C "$(git rev-parse --show-toplevel)" archive "$rev" research/gnustep-config spec/arm64 | tar -x -C "$dir/n01-1"
  gsc="$dir/n01-1/research/gnustep-config"
fi
echo "N01-1 config: $gsc"
[ -d "$dir/src/libs-base" ] || sh "$gsc/tools/fetch.sh" "$dir/src"
python3 -I "$gsc/tools/gen.py" "$dir/src" "$dir/work" "$dir/out"
python3 -I tools/layer.py run "$gsc" "$dir/src" "$dir/work" "$dir/out" "$dir/results"
python3 -I tools/layer.py audit "$gsc" "$dir/src" "$dir/work" "$dir/out"
# Byte-for-byte with the recorded clang; with another clang (CI's Debian clang)
# the same result per control and TU. layer.py run has already required each
# failing control's first error to match gaps.json.
python3 -I tools/layer.py compare results/controls.json "$dir/results/controls.json"
GSC_CONFIG="$gsc" GSC_SRC="$dir/src" GSC_OUT="$dir/out" GSC_WORK="$dir/work-tests" python3 -I tests/test_layer.py -v
./check.sh
