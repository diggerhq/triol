#!/bin/sh
# Networked, pinned header check. No Foundation build required.
set -eu
cd "$(dirname "$0")"
. ./pins.sh
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
extract "$LINK" research/objc-link-surface "$w"
matrix=../v2-demand/matrix.tsv
echo "46eba7f43a14e430221053bb96cfeae2b6b4a50b35271b530edf5775720b028c  $matrix" | sha256sum -c -
python3 -IB "$w/research/objc-link-surface/tools/closure.py" "$w/research/objc-link-surface/results" "$matrix" --check

# R04 #244 daa04e36 runtime/icu/import/icu.json
curl -fsSL --retry 2 https://github.com/unicode-org/icu/releases/download/release-78.3/icu4c-78.3-sources.tgz -o "$w/icu.tgz"
echo "3a2e7a47604ba702f345878308e6fefeca612ee895cf4a5f222e7955fabfe0c0  $w/icu.tgz" | sha256sum -c -
mkdir "$w/icu"
tar xzf "$w/icu.tgz" -C "$w/icu" --strip-components=1 --wildcards '*/source/*/unicode/*.h'

# I02 gitlinks. Only materialize the files used by the classifier.
headers() {
    name=$1
    rev=$2
    shift 2
    git init -q "$w/git-$name"
    git -C "$w/git-$name" fetch -q --depth 1 "https://github.com/darlinghq/darling-$name.git" "$rev"
    git -C "$w/git-$name" archive "$rev" "$@" >"$w/$name.tar"
}
headers icu 89b3618a521950763c46a3cea07c4e36e0cb3baf \
    icu/icu4c/source/common/unicode/ualoc.h icu/icu4c/source/i18n/unicode/udatpg.h \
    icu/icu4c/source/i18n/unicode/uameasureformat.h
mkdir "$w/darling-icu"
tar xf "$w/icu.tar" -C "$w/darling-icu" --strip-components=2
headers libxpc 12de628b8d1c9a62cb705d3a1832ab2c65d7ce5d \
    include/xpc/connection.h include/xpc/endpoint.h include/xpc/xpc.h src/date.m
mkdir "$w/libxpc"
tar xf "$w/libxpc.tar" -C "$w/libxpc"
python3 -I ../../policy/imports/imports.py scan "$w/libxpc"

python3 -I surface.py "$w" "$matrix" "$w"
for f in libicucore.tsv libxpc.tsv libicucore.tbd libxpc.tbd; do
    cmp "$f" "$w/$f"
done
echo 'Both surfaces and TBDs match. Uncited additions rejected.'
