#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
case ${1-} in
  '') exec python3 -I check.py ;;
  --full) ;;
  *) echo "usage: $0 [--full]" >&2; exit 2 ;;
esac

cache=${GSC_SCRATCH:-$(mktemp -d)}
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
dir=$(mktemp -d "$cache/run.XXXXXXXX")
echo "scratch: $dir"
root=$(git rev-parse --show-toplevel)
extract() {
  rev=$1
  shift
  git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch -q origin "$rev"
  git -C "$root" archive "$rev" "$@" > "$dir/input.tar"
  tar xf "$dir/input.tar" -C "$dir"
}
extract e4f5f6d7933d42a7d6ff46da738418c94f8599ad research/gnustep-objc4-compat
extract c7637b5b6eeee3968325fb0a308485d9d75fc3bc research/gnustep-config spec/arm64
gsc=$dir/research/gnustep-config
layer=$dir/research/gnustep-objc4-compat
sh "$gsc/tools/fetch.sh" "$cache/src"
python3 -I "$gsc/tools/gen.py" "$cache/src" "$dir/work" "$dir/out"
python3 -I "$layer/tools/layer.py" audit "$gsc" "$cache/src" "$dir/work" "$dir/out"
exec python3 -IB check.py "$dir" "$cache/src"
