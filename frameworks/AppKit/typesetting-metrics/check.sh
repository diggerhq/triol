#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
archive() {
    local rev=$1 path=$2
    if ! git cat-file -e "$rev^{commit}" 2>/dev/null; then
        git fetch --no-tags --depth=1 origin "$rev"
    fi
    git -C ../../.. archive "$rev" "$path" | tar -xC "$tmp"
}
archive e369a4ec10a88516e39806a7e2f698bb0cec10f3 frameworks/AppKit/typesetting
archive c199b3ef18ff07789f0c6bcba12c41439729f915 frameworks/CoreText
archive 9292e7ebbc3be3d4fc16e9350fdac502bd3aaa9a frameworks/AppKit/linebreak-ucd
ts=$tmp/frameworks/AppKit/typesetting
ct=$tmp/frameworks/CoreText
python3 -IB ucd.py "$tmp" "$tmp/frameworks/AppKit/linebreak-ucd" "${@}"
python3 -IB ../../../policy/imports/imports.py --root "$tmp" import "$tmp/spec.json" --source "$tmp/stage"
ucd=$tmp/third_party/ucd-16.0.0
font=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf
echo "57f73e11f51999432bf7ab22ce55b6f945d5eca1bf824404cfa9ec2e3718c84e  $font" | sha256sum -c -
export TIROL_CT_FONT_PATH=$tmp/fonts
mkdir "$TIROL_CT_FONT_PATH"
cp "$font" "$TIROL_CT_FONT_PATH/"
sha256sum "$ts/tests/layout.txt" "$ucd/auxiliary/GraphemeBreakTest.txt" "$ucd/BidiCharacterTest.txt" | sed "s|$tmp/||"
pkg-config --modversion harfbuzz freetype2 icu-uc fribidi
sh "$ts/check.sh" > "$tmp/baseline"
tail -1 "$tmp/baseline"
cc=${CC:-cc}
flags=(-std=c11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror -Wno-unused-parameter -Wno-format-truncation
       -I. -I"$ts" -I"$ts/tests" -I"$ct/include" -I"$ct/src" -I"$ct/tests/stubs/cf" -I"$ct/tests/stubs/cg"
       $(pkg-config --cflags harfbuzz freetype2 icu-uc fribidi))
libs=($(pkg-config --libs harfbuzz freetype2 icu-uc fribidi) -lm)
if [[ ${SANITIZE:-0} == 1 ]]; then flags+=(-fsanitize=address,undefined -fno-sanitize-recover=all); fi
"$cc" "${flags[@]}" unicode.c conformance.c "${libs[@]}" -o "$tmp/conformance"
"$tmp/conformance" "$ucd/auxiliary/GraphemeBreakTest.txt" "$ucd/BidiCharacterTest.txt"
"$cc" "${flags[@]}" -shared -fPIC "$ct"/src/*.c "$ct"/tests/stubs/*/*.c "$ts"/{layout,linebreak,text}.c unicode.c \
    -o "$tmp/base.so" "${libs[@]}"
build() {
    "$cc" "${flags[@]}" -ffunction-sections -Wl,--gc-sections "$1" test.c "$tmp/base.so" "${libs[@]}" -o "$tmp/test"
}
build metrics.c
"$tmp/test" "$ts/tests/layout.txt"
mutant() {
    sed "$1" metrics.c > "$tmp/mutant.c"
    build "$tmp/mutant.c"
    status=0
    "$tmp/test" "$ts/tests/layout.txt" > "$tmp/result" 2>&1 || status=$?
    test "$status" = 1
    grep "^FAIL $2 " "$tmp/result" | sed 's/^/caught mutant /'
}
# Force one advance per scalar, even inside a ZWJ sequence.
mutant '/TsBreak original\[/i\
    for (uint32_t u=0;u<t->length;) {\
        uint32_t at=u, c; U16_NEXT(t->units,u,t->length,c);\
        TsAttributes a=t->attrs[ts_attrs_at(t,at)];\
        out->boundary[at]=true;\
        p->width[at]=scalar((void*)p->fonts,a.font,a.size,c)/64.0;\
    }' emoji-zwj
mutant 's/int logical = b.order\[k\];/int logical = k;/' bidi-line
echo 'U04-2-2 PASS'
