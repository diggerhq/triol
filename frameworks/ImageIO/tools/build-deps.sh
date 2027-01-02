#!/bin/sh
# Q04: build the pinned codec libraries (static, host) into build/prefix.
# Sources come from tools/fetch.py (build/third_party or build/pending). Run from anywhere.
set -eu
FW="$(cd "$(dirname "$0")/.." && pwd)"
B="$FW/build"; P="$B/prefix"; J="${JOBS:-$(nproc 2>/dev/null || echo 4)}"
src() { if [ -d "$B/third_party/$1" ]; then echo "$B/third_party/$1"; else echo "$B/pending/$1"; fi; }
[ -f "$P/.stamp" ] && [ "$(cat "$P/.stamp")" = "$(cat "$FW/import/lock.json" | sha256sum)" ] && { echo "deps: up to date"; exit 0; }
rm -rf "$P" "$B/obj"; mkdir -p "$P" "$B/obj"
C="-DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$P -DCMAKE_PREFIX_PATH=$P -DBUILD_SHARED_LIBS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DCMAKE_INSTALL_LIBDIR=lib"
cm() { n=$1; shift; cmake -S "$(src "$n")" -B "$B/obj/$n" $C "$@" >"$B/obj/$n.log" 2>&1 && cmake --build "$B/obj/$n" -j "$J" >>"$B/obj/$n.log" 2>&1 && cmake --install "$B/obj/$n" >>"$B/obj/$n.log" 2>&1 || { tail -30 "$B/obj/$n.log"; echo "deps: $n FAILED"; exit 1; }; echo "deps: $n ok"; }
cm zlib -DZLIB_BUILD_TESTING=OFF -DZLIB_BUILD_SHARED=OFF -DZLIB_BUILD_STATIC=ON -DZLIB_INSTALL_COMPAT_DLL=OFF
cm libpng -DPNG_SHARED=OFF -DPNG_STATIC=ON -DPNG_TESTS=OFF -DPNG_TOOLS=OFF -DPNG_FRAMEWORK=OFF -DZLIB_ROOT=$P -DZLIB_USE_STATIC_LIBS=ON
cm libjpeg-turbo -DENABLE_SHARED=OFF -DENABLE_STATIC=ON -DWITH_TURBOJPEG=OFF -DWITH_SIMD=OFF -DWITH_TOOLS=OFF -DWITH_TESTS=OFF
cm libwebp -DWEBP_BUILD_ANIM_UTILS=OFF -DWEBP_BUILD_CWEBP=OFF -DWEBP_BUILD_DWEBP=OFF -DWEBP_BUILD_GIF2WEBP=OFF -DWEBP_BUILD_IMG2WEBP=OFF -DWEBP_BUILD_VWEBP=OFF -DWEBP_BUILD_WEBPINFO=OFF -DWEBP_BUILD_WEBPMUX=OFF -DWEBP_BUILD_EXTRAS=OFF -DWEBP_USE_THREAD=OFF -DWEBP_BUILD_LIBWEBPMUX=ON
cm libtiff -Dtiff-tools=OFF -Dtiff-tests=OFF -Dtiff-contrib=OFF -Dtiff-docs=OFF -Dtiff-deprecated=OFF -Dcxx=OFF -Dzlib=ON -Djpeg=ON -Dold-jpeg=OFF -Djbig=OFF -Dlerc=OFF -Dlzma=OFF -Dzstd=OFF -Dwebp=OFF -Dlibdeflate=OFF -DZLIB_ROOT=$P -DJPEG_INCLUDE_DIR=$P/include -DJPEG_LIBRARY=$P/lib/libjpeg.a
# giflib ships a plain Makefile; compile the library sources directly.
G="$(src giflib)"; mkdir -p "$B/obj/giflib"
for f in dgif_lib egif_lib gifalloc gif_err gif_font gif_hash openbsd-reallocarray quantize; do
  ${CC:-cc} -O2 -fPIC -c "$G/$f.c" -o "$B/obj/giflib/$f.o"
done
ar rcs "$P/lib/libgif.a" "$B/obj/giflib"/*.o && cp "$G/gif_lib.h" "$P/include/" && echo "deps: giflib ok"
cat "$FW/import/lock.json" | sha256sum > "$P/.stamp"
