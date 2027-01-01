#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")"
root=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
archive() {
    if ! git -C "$root" cat-file -e "$1^{commit}" 2>/dev/null; then
        git -C "$root" fetch --no-tags --depth=1 origin "$1"
    fi
    git -C "$root" archive "$1" "$2" | tar -xC "$tmp"
}
archive e369a4ec10a88516e39806a7e2f698bb0cec10f3 frameworks/AppKit/typesetting
archive e5df1ac580cc17847dde8be18735385346228e8a frameworks/AppKit/typesetting-metrics
archive c199b3ef18ff07789f0c6bcba12c41439729f915 frameworks/CoreText
archive 9292e7ebbc3be3d4fc16e9350fdac502bd3aaa9a frameworks/AppKit/linebreak-ucd
ct=$tmp/frameworks/CoreText
metrics=$tmp/frameworks/AppKit/typesetting-metrics
old=$tmp/frameworks/AppKit/typesetting
sh check.sh > "$tmp/core"
tail -1 "$tmp/core"
# #381 runs git archive with root-relative paths after changing directory.
# Supply its working directory without changing the pinned script.
ln -s "$root/policy" "$tmp/policy"
(
    export root
    git() { command git -C "$root" "$@"; }
    export -f git
    bash "$metrics/check.sh" "$@"
)
export TIROL_CT_FONT_PATH=$tmp/fonts
mkdir "$TIROL_CT_FONT_PATH"
cp /usr/share/fonts/truetype/dejavu/DejaVuSans.ttf "$TIROL_CT_FONT_PATH/"
cc=${CC:-cc}
flags=(-ffunction-sections -Wl,--gc-sections -std=c11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror -Wno-unused-parameter -Wno-format-truncation
       -I. -Itests -I"$metrics" -I"$ct/include" -I"$ct/src" -I"$ct/tests/stubs/cf" -I"$ct/tests/stubs/cg"
       $(pkg-config --cflags harfbuzz freetype2 icu-uc fribidi))
libs=($(pkg-config --libs harfbuzz freetype2 icu-uc fribidi) -lm)
if [[ ${SANITIZE:-0} == 1 ]]; then flags+=(-fsanitize=address,undefined -fno-sanitize-recover=all); fi
"$cc" "${flags[@]}" -shared -fPIC "$ct"/src/*.c "$ct"/tests/stubs/*/*.c "$metrics/unicode.c" \
    linebreak.c text.c layout.c -o "$tmp/base.so" "${libs[@]}"
# Resolve #381's private include of layout.c against #334, with today's header.
"$cc" -I"$old" "${flags[@]}" -include ./typesetting.h -c tests/bridge.c -o "$tmp/bridge.o"
build() {
    "$cc" "${flags[@]}" "$1" "$2" "$tmp/bridge.o" "$tmp/base.so" "${libs[@]}" -o "$tmp/test"
}
"$cc" "${flags[@]}" -Dct_layout=native_layout -c "$metrics/test.c" -o "$tmp/replay.o"
build ct_shaper.c "$tmp/replay.o"
"$tmp/test" tests/layout.txt
build ct_shaper.c tests/shaping.c
"$tmp/test"
mutant() {
    sed "$1" "$2" > "$tmp/mutant.c"
    if [[ $2 == ct_shaper.c ]]; then build "$tmp/mutant.c" tests/shaping.c
    else build ct_shaper.c "$tmp/mutant.c"; fi
    status=0
    "$tmp/test" > "$tmp/out" 2>&1 || status=$?
    test "$status" = 1
    grep "^FAIL $3 " "$tmp/out" | sed 's/^/caught mutant /'
}
mutant 's/TsRange context = para;/TsRange context = line;/' ct_shaper.c joining-context
grep -F 'range [0,4) 26.89453 pt' "$tmp/out"
mutant 's/ts_relayout(&live, &t, edit)/TS_OK/' tests/shaping.c incremental-equality
mutant 's/raw\[i\] = ctx->raw\[first + i\];/raw[i] += 0;/' ct_shaper.c edge-kern
echo 'U04-2-2-1 PASS'
