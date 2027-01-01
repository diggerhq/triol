#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
extract() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$1"
    git -C ../.. archive "$1:$2" | tar -x -C "$3"
}
cg=$work/cg
ct=$work/ct
mkdir "$cg" "$ct" "$work/sans" "$work/serif"
extract defa3a5681277a884f80cd8bb4077e9b2dc8fc54 frameworks/CoreGraphics/2d "$cg"
extract c199b3ef18ff07789f0c6bcba12c41439729f915 frameworks/CoreText "$ct"
curl -fsSL https://deb.debian.org/debian/pool/main/f/fonts-dejavu/fonts-dejavu-core_2.37-8_all.deb -o "$work/fonts.deb"
(cd "$work" && echo "86635b3d25b3655fc11cb3ecc3af59f0bf19643b02b94f2de48bd10253cdba12  fonts.deb" | sha256sum -c -)
dpkg-deb -x "$work/fonts.deb" "$work/fonts"
fonts=$work/fonts/usr/share/fonts/truetype/dejavu
ln -s "$fonts/DejaVuSans.ttf" "$work/sans/"
ln -s "$fonts/DejaVuSerif.ttf" "$work/serif/"
(cd "$work" && sha256sum -c - <<'HASH'
57f73e11f51999432bf7ab22ce55b6f945d5eca1bf824404cfa9ec2e3718c84e  sans/DejaVuSans.ttf
8cb29f7db250ebb2551a6ce2c1e0bfd5a0eb520e9e233370db0493e82e1f36f7  serif/DejaVuSerif.ttf
HASH
)
pkg-config --modversion harfbuzz freetype2 icu-uc cairo
"${CC:-cc}" -std=c11 -D_GNU_SOURCE -O2 -I"$cg/include" -I"$cg/tests/stubs" \
   -I"$ct/include" -I"$ct/tests/stubs/cf" -include tests/getters.h \
   "$cg"/src/*.c "$ct"/src/*.c "$ct/tests/stubs/cf/cf.c" tests/draw.c \
   -Wl,--wrap=hb_shape $(pkg-config --cflags --libs harfbuzz freetype2 icu-uc) -lm -o "$work/draw"
for mode in normal shift unkerned fallback; do
    face=sans
    if [[ $mode == fallback ]]; then face=serif; fi
    TIROL_CT_FONT_PATH="$work/$face" "$work/draw" "$mode" "$work/$mode.rgba" >"$work/$mode.txt"
done
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror tests/reference.c \
   $(pkg-config --cflags --libs cairo-ft fontconfig harfbuzz freetype2) -o "$work/oracle"
"$work/oracle" "$work/sans/DejaVuSans.ttf" "$work/reference.png" >"$work/reference.txt"
python3 tests/verify.py "$work"
