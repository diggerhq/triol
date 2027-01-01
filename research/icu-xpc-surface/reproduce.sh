#!/bin/sh
set -eu
cd "$(dirname "$0")"
w=${1:?provide an absolute scratch directory}
case "$w" in /*) ;; *) exit 2;; esac
[ ! -d /usr/lib/llvm-19/bin ] || export PATH="/usr/lib/llvm-19/bin:$PATH"
export CC=clang
mkdir -p "$w/pins"
. ./pins.sh
extract "$N01" research/foundation-choice "$w/pins"
extract "$LINK" research/objc-link-surface "$w/pins"
base="$w/pins/research/foundation-choice"
pin="$w/pins/research/objc-link-surface"
if [ ! -f "$w/build.json" ]; then
    sh "$base/tools/fetch.sh" "$w/src"
    (cd "$base" && N01_ONLY='^(darling-foundation|darling-corefoundation|darling-cfnetwork|darling-cocotron/CoreAutoLayout)/' \
        python3 -I tools/compile.py candidates.json "$w/src" "$w/src/darling" "$w/work" "$w/build.json" 8)
fi
d="$w/src/darling"
clang -target arm64-apple-macosx11 -nostdinc -isystem "$(clang -print-resource-dir)/include" \
    -isystem "$d/src/include" -isystem "$d/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include" \
    -I "$w/work/objc4-include" -fno-objc-arc -c "$pin/tests/consumer.m" -o "$w/consumer.o"
python3 -IB relink.py "$pin" "$w"
cmp link.json "$w/link.json"
