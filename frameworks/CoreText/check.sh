#!/bin/sh
# Q03 CoreText checks. Runs on debian:trixie-slim with:
#   build-essential pkg-config libharfbuzz-dev libfreetype-dev libicu-dev libharfbuzz-bin python3 ca-certificates
# Fonts are fetched by pinned URL and sha256 into $TIROL_CT_FONT_CACHE (never committed).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${TIROL_CT_OUT:-${TMPDIR:-/tmp}/tirol-coretext}
cache=${TIROL_CT_FONT_CACHE:-${TMPDIR:-/tmp}/tirol-ct-font-cache}
fonts=$out/fonts
mkdir -p "$out"
rm -rf "$fonts"
python3 -I -B "$here/tests/fetch_fonts.py" "$cache" "$fonts"

CC=${CC:-cc}
CFLAGS="-std=c11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror -Wno-unused-parameter -Wno-format-truncation"
INC="-I$here/include -I$here/src -I$here/tests/stubs/cf -I$here/tests/stubs/cg $(pkg-config --cflags harfbuzz freetype2 icu-uc)"
LIBS="$(pkg-config --libs harfbuzz freetype2 icu-uc) -lm"
SRC="$here/src/ct_core.c $here/src/ct_registry.c $here/src/ct_font.c $here/src/ct_line.c $here/src/ct_frame.c $here/tests/stubs/cf/cf.c $here/tests/stubs/cg/cg.c"

build() { # name, extra flags, test source
  $CC $CFLAGS $2 $INC -o "$out/$1" $SRC "$3" $LIBS
}
build ct_dump "" "$here/tests/ct_dump.c"
build ct_dump_fault "-DTIROL_CT_FAULT_CLUSTER=1" "$here/tests/ct_dump.c"
build ct_unit "" "$here/tests/ct_unit.c"

# Empty system font path: the tests see only the fonts they register.
mkdir -p "$out/empty"
export TIROL_CT_FONT_PATH="$out/empty"
corpus=$here/tests/corpus/corpus.txt
echo "corpus sha256: $(sha256sum "$corpus" | cut -d' ' -f1)"

"$out/ct_dump" "$corpus" "$fonts" > "$out/observed.json"
python3 -I -B "$here/tests/reference.py" "$corpus" "$fonts" > "$out/reference.json"
echo "== positive: ct_dump vs independent hb-shape reference (1/64 pt)"
python3 -I -B "$here/tests/compare.py" "$out/reference.json" "$out/observed.json"

echo "== negative 1: one Arabic string index mutated in the reference must FAIL"
python3 -I -B "$here/tests/mutate.py" "$out/reference.json" arabic-harakat > "$out/reference-mutated.json"
if python3 -I -B "$here/tests/compare.py" "$out/reference-mutated.json" "$out/observed.json" > "$out/neg1.txt"; then
  echo "negative control 1 NOT caught"; exit 1
fi
grep FAIL "$out/neg1.txt" | head -3

echo "== negative 2: build with grapheme cluster level (fault) must FAIL on Arabic"
"$out/ct_dump_fault" "$corpus" "$fonts" > "$out/observed-fault.json"
if python3 -I -B "$here/tests/compare.py" "$out/reference.json" "$out/observed-fault.json" > "$out/neg2.txt"; then
  echo "negative control 2 NOT caught"; exit 1
fi
grep FAIL "$out/neg2.txt" | head -3

echo "== unit tests"
TIROL_CT_FONT_PATH="$fonts" "$out/ct_unit"

echo "== unsupported entry points trap"
for i in 0 1 2 3 4 5 6 7 8 9 10; do
  set +e
  TIROL_CT_FONT_PATH="$fonts" "$out/ct_unit" --trap "$i" > "$out/trap.txt" 2>&1
  rc=$?
  set -e
  if [ $rc -eq 0 ] || ! grep -q "^Q03 UNSUPPORTED ct_" "$out/trap.txt"; then echo "trap $i did not trap"; cat "$out/trap.txt"; exit 1; fi
  sed -n 's/^\(Q03 UNSUPPORTED [a-z_]*\).*/\1/p' "$out/trap.txt"
done
echo "Q03 CoreText checks: PASS"
