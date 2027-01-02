#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
here=$PWD
repo=$(git rev-parse --show-toplevel)
cache=${GSC_SCRATCH:-$(mktemp -d)}
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
run=$(mktemp -d "$cache/archive.XXXXXXXX")
echo "scratch $run"
extract() {
    rev=$1
    shift
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch -q origin "$rev"
    git -C "$repo" archive "$rev" "$@" > "$run/input.tar"
    tar xf "$run/input.tar" -C "$run"
}
extract c7637b5b6eeee3968325fb0a308485d9d75fc3bc research/gnustep-config spec/arm64
extract e4f5f6d7933d42a7d6ff46da738418c94f8599ad research/gnustep-objc4-compat
extract da2b8843ce4b64c8d5ad8849410cc614d73c4fd5 research/gnustep-imp-casts
extract d542b3d14456bfde6f1af49c0018d30bd7cf5503 research/gnustep-objc-encoding
gsc=$run/research/gnustep-config
sh "$gsc/tools/fetch.sh" "$cache/src"
cmp patches/COPYING.LIB "$cache/src/libs-base/COPYING.LIB"
python3 -I "$gsc/tools/gen.py" "$cache/src" "$run/work" "$run/out"
cd "$run/research/gnustep-imp-casts"
python3 -IB check.py "$run" "$cache/src"
cd "$here"
exec python3 -IB check.py "$run" "$cache/src"
