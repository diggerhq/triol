#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
pin=c199b3ef18ff07789f0c6bcba12c41439729f915
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Never check out or update the prerequisite branch in the caller's repository.
repo=../..
if ! git cat-file -e "$pin^{commit}" 2>/dev/null; then
    repo=$out/repo
    git init -q "$repo"
    git -C "$repo" fetch -q --depth=1 https://github.com/diggerhq/triol.git "$pin"
fi
git -C "$repo" archive "$pin" -- frameworks/CoreText | tar -xC "$out"
qa=$PWD
cd "$out/frameworks/CoreText"
echo "Q03 $pin"
hb-shape --version
pkg-config --modversion harfbuzz freetype2 icu-uc
libs=(harfbuzz freetype2 icu-uc)
build() {
    # shellcheck disable=SC2046
    "${CC:-cc}" -std=c11 -D_GNU_SOURCE -O1 -Iinclude -Isrc -Itests/stubs/cf -Itests/stubs/cg \
        src/ct_{core,registry,font,line,frame}.c tests/stubs/{cf/cf,cg/cg}.c tests/ct_dump.c \
        $(pkg-config --cflags --libs "${libs[@]}") -lm "$@"
}
build -o "$out/ct_dump"
build "$qa/no_kern.c" -Wl,--wrap=hb_shape -o "$out/no_kern"
cd "$qa"
mkdir "$out/empty"
TIROL_CT_FONT_PATH="$out/empty" python3 -I -B verify.py "$out"
