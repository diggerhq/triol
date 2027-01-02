#!/bin/sh
# Builds the X01 libwayland test client. Usage: client/build.sh OUT_DIR
# Needs a C compiler, pkg-config, libwayland-client, wayland-scanner and
# wayland-protocols (Debian: libwayland-dev wayland-protocols pkg-config).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$1
mkdir -p "$OUT"
XML=$(pkg-config --variable=pkgdatadir wayland-protocols)/stable/xdg-shell/xdg-shell.xml
wayland-scanner client-header "$XML" "$OUT/xdg-shell-client-protocol.h"
wayland-scanner private-code "$XML" "$OUT/xdg-shell-protocol.c"
${CC:-cc} -std=c11 -O2 -Wall -Wextra -Werror -I"$OUT" -o "$OUT/tirol-wl-test" \
    "$HERE/tirol-wl-test.c" "$OUT/xdg-shell-protocol.c" $(pkg-config --cflags --libs wayland-client)
