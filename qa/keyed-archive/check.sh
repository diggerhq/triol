#!/bin/sh
set -eu
cd "$(dirname "$0")"
pin=2703cb638802eeaeed6fe7cdbc12ae3ed106b0a6
if ! git cat-file -e "$pin^{commit}" 2>/dev/null; then
    git fetch --no-tags --depth=1 origin "$pin"
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "N05 $pin"
git -C ../.. archive "$pin:frameworks/Foundation/coding" > "$tmp/coding.tar"
tar -xf "$tmp/coding.tar" -C "$tmp"
"${CC:-cc}" -std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -I"$tmp/include" \
    "$tmp"/src/*.c "$tmp/tests/stub_graph.c" "$tmp/tests/tc_tool.c" -lm -o "$tmp/reader"
python3 -I verify.py "$tmp/reader"
