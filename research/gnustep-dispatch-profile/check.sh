#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
here=$PWD
root=$(git rev-parse --show-toplevel)
dir=$(mktemp -d)
echo "scratch $dir"
cd "$root"
archive() {
    rev=$1
    shift
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch -q origin "$rev"
    git archive "$rev" "$@" > "$dir/input.tar"
    tar -xf "$dir/input.tar" -C "$dir"
}
archive c7637b5b6eeee3968325fb0a308485d9d75fc3bc research/gnustep-config spec/arm64
archive e4f5f6d7933d42a7d6ff46da738418c94f8599ad research/gnustep-objc4-compat
archive d542b3d14456bfde6f1af49c0018d30bd7cf5503 research/gnustep-objc-encoding
archive 1a59ab4af7cd21aefbe66152e05b0999eb908bb0 runtime/objc
cd "$dir"
config=$dir/research/gnustep-config
sh "$config/tools/fetch.sh" "$dir/src"
python3 -I "$config/tools/gen.py" "$dir/src" "$dir/work" "$dir/out"
python3 -I runtime/objc/tools/build.py --ncsa-cache src/objc4/runtime
python3 -IB "$here/check.py" "$dir"
