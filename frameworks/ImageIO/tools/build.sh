#!/usr/bin/env bash
# Q04: compile libTirolImageIO.a (src/) with the test stubs (tests/stub/) and the probe.
# Usage: tools/build.sh [asan]   -> build/lib, build/bin (asan: build/asan/...)
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
flavor="${1:-plain}"
out="$here/build/$flavor"
pre="$here/build/prefix"
CC="${CC:-cc}"
CFLAGS=(-std=c11 -D_DEFAULT_SOURCE -O1 -g -Wall -Wextra -Werror -Wno-unused-parameter
        -I"$here/include" -I"$here/tests/stub/include" -I"$pre/include")
if [ "$flavor" = asan ]; then
  CFLAGS+=(-fsanitize=address,undefined -fno-sanitize-recover=undefined -fno-omit-frame-pointer)
fi
mkdir -p "$out/obj" "$out/bin"
objs=()
for f in "$here"/src/*.c "$here"/tests/stub/*.c; do
  o="$out/obj/$(basename "$(dirname "$f")")_$(basename "$f" .c).o"
  "$CC" "${CFLAGS[@]}" -c "$f" -o "$o"
  objs+=("$o")
done
rm -f "$out/libTirolImageIO.a"
ar rcs "$out/libTirolImageIO.a" "${objs[@]}"
LIBS=("$pre/lib/libtiff.a" "$pre/lib/libwebpdemux.a" "$pre/lib/libwebp.a" "$pre/lib/libsharpyuv.a"
      "$pre/lib/libpng16.a" "$pre/lib/libjpeg.a" "$pre/lib/libgif.a" "$pre/lib/libz.a" -lm)
"$CC" "${CFLAGS[@]}" "$here/tests/probe.c" "$out/libTirolImageIO.a" "${LIBS[@]}" -o "$out/bin/probe"
echo "built $out/bin/probe"
# Fixture generator for the lossy formats (encoders only; not part of the library).
"$CC" "${CFLAGS[@]}" "$here/tests/gen_lossy.c" "$pre/lib/libwebpmux.a" "$pre/lib/libwebp.a" "$pre/lib/libsharpyuv.a" \
      "$pre/lib/libjpeg.a" -lm -lpthread -o "$out/bin/gen_lossy"
echo "built $out/bin/gen_lossy"
