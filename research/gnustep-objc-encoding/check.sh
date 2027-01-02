#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
python3 -I check.py
[ "${1:-}" = --full ] || exit 0
here=$PWD
root=$(git rev-parse --show-toplevel)
dir=${GSC_SCRATCH:-$(mktemp -d)}
mkdir -p "$dir/pins"
dir=$(cd "$dir" && pwd)
echo "scratch $dir"
cd "$root"
archive() {
    rev=$1
    shift
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch -q origin "$rev"
    git archive "$rev" "$@" > "$dir/input.tar"
    tar -xf "$dir/input.tar" -C "$dir/pins"
}
archive c7637b5b6eeee3968325fb0a308485d9d75fc3bc research/gnustep-config spec/arm64
archive e4f5f6d7933d42a7d6ff46da738418c94f8599ad research/gnustep-objc4-compat
cd "$here"
gsc="$dir/pins/research/gnustep-config"
sh "$gsc/tools/fetch.sh" "$dir/src"
python3 -I "$gsc/tools/gen.py" "$dir/src" "$dir/work" "$dir/out"
python3 -IB consumers.py "$dir"
