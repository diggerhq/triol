#!/usr/bin/env bash
# X02 build. Usage: tools/build.sh [host|macho|all]   (default all)
# Products go to $X02_OUT (default ${TMPDIR:-/tmp}/x02-build), never into Git.
# Host: wayland-scanner, libwayland-client in two variants
#   upstream  - upstream wayland-os.c + system libffi (reference)
#   darwin    - darwin/wayland-os-darwin.c + darwin mini-ffi + compat header
# plus libtirol-window and the probe linked against each.
# Mach-O: arm64 macOS 11 dylibs + probe built with clang/ld64.lld against the
# L05 stand-in headers/stub libSystem in tests/stubs/darwin-sdk (no Apple SDK).
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
OUT=${X02_OUT:-${TMPDIR:-/tmp}/x02-build}
WHAT=${1:-all}
WL=$HERE/third_party/wayland
WP=$HERE/third_party/wayland-protocols
CC=${CC:-cc}
CLANG=${CLANG:-clang}
mkdir -p "$OUT/gen/cfg" "$OUT/host" "$OUT/macho"
G=$OUT/gen

gen() {
  sed -e 's/@WAYLAND_VERSION_MAJOR@/1/;s/@WAYLAND_VERSION_MINOR@/24/;s/@WAYLAND_VERSION_MICRO@/0/;s/@WAYLAND_VERSION@/1.24.0/' \
    "$WL/src/wayland-version.h.in" > "$G/wayland-version.h"
  : > "$G/config.h"
  # shellcheck disable=SC2046
  $CC -O1 -Wno-deprecated-declarations -I"$G" -I"$WL/src" -DHAVE_STRNDUP=1 -DPACKAGE_VERSION='"1.24.0"' \
    $(pkg-config --cflags expat) -o "$G/wayland-scanner" "$WL/src/scanner.c" "$WL/src/wayland-util.c" \
    $(pkg-config --libs expat)
  local S=$G/wayland-scanner
  $S client-header "$WL/protocol/wayland.xml" "$G/wayland-client-protocol.h"
  $S public-code "$WL/protocol/wayland.xml" "$G/wayland-protocol.c"
  $S client-header "$WP/stable/xdg-shell/xdg-shell.xml" "$G/xdg-shell-client-protocol.h"
  $S private-code "$WP/stable/xdg-shell/xdg-shell.xml" "$G/xdg-shell-protocol.c"
  $S client-header "$HERE/protocol/tirol-window-v1.xml" "$G/tirol-window-v1-client-protocol.h"
  $S public-code "$HERE/protocol/tirol-window-v1.xml" "$G/tirol-window-v1-protocol.c"
}

WLSRC=("$WL/src/wayland-client.c" "$WL/src/connection.c" "$WL/src/wayland-util.c" "$G/wayland-protocol.c")
INC=(-I"$G" -I"$WL/src" -I"$HERE/src")

host() {
  local H=$OUT/host CF=(-O1 -g -fPIC -fvisibility=hidden -Wall -Wno-unused-parameter)
  # shellcheck disable=SC2046
  $CC "${CF[@]}" "${INC[@]}" -I"$G/cfg" $(pkg-config --cflags libffi) -shared -o "$H/libwayland-client-upstream.so" \
    "${WLSRC[@]}" "$WL/src/wayland-os.c" $(pkg-config --libs libffi) -lpthread -lm
  $CC "${CF[@]}" -I"$HERE/darwin/include" "${INC[@]}" -DX02_COMPAT_NO_MSG_NOSIGNAL \
    -include "$HERE/darwin/include/wl-darwin-compat.h" -shared -o "$H/libwayland-client-darwin.so" \
    "${WLSRC[@]}" "$HERE/darwin/wayland-os-darwin.c" "$HERE/darwin/minffi.c" -lpthread -lm
  $CC "${CF[@]}" "${INC[@]}" -shared -o "$H/libtirol-window.so" \
    "$HERE/src/tirol-window-client.c" "$G/tirol-window-v1-protocol.c" "$G/xdg-shell-protocol.c"
  for v in upstream darwin; do
    $CC -O1 -g -Wall -Wno-unused-parameter "${INC[@]}" -o "$H/probe-$v" "$HERE/tests/probe.c" \
      "$G/xdg-shell-protocol.c" -L"$H" -ltirol-window "$H/libwayland-client-$v.so" -Wl,-rpath,"$H"
  done
  $CC -O1 -g -Wall -I"$HERE/darwin/include" -o "$H/minffi-test" "$HERE/tests/minffi_test.c" "$HERE/darwin/minffi.c"
  echo "host build OK: $H"
}

macho() {
  local M=$OUT/macho SDK=$HERE/tests/stubs/darwin-sdk
  local T=(-target arm64-apple-macos11 -nostdlibinc -isystem "$SDK/include" -O2 -fPIC -fvisibility=hidden
           -Wall -Wno-unused-parameter -fno-stack-protector -D__DARWIN_STUB_SDK=1)
  [ -n "${CLANG_RESOURCE_DIR:-}" ] && T+=(-resource-dir "$CLANG_RESOURCE_DIR")
  local objs=() f o
  for f in "${WLSRC[@]}" "$HERE/darwin/wayland-os-darwin.c" "$HERE/darwin/minffi.c"; do
    o=$M/wl-$(basename "$f" .c).o
    $CLANG "${T[@]}" -I"$HERE/darwin/include" "${INC[@]}" -include "$HERE/darwin/include/wl-darwin-compat.h" \
      -c "$f" -o "$o"
    objs+=("$o")
  done
  local syms
  syms=$(grep -v '^#' "$SDK/libSystem.symbols" | grep . | sed "s/.*/'&'/" | paste -sd, -)
  mkdir -p "$M/sdk"
  printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '/usr/lib/libSystem.B.dylib'\ncurrent-version: 1319\nexports:\n  - targets: [ arm64-macos ]\n    symbols: [ %s ]\n...\n" \
    "$syms" > "$M/sdk/libSystem.B.tbd"
  local LIBSYS=$M/sdk/libSystem.B.tbd
  local LD=("${LD64:-ld64.lld}" -arch arm64 -platform_version macos 11.0 11.0)
  "${LD[@]}" -dylib -install_name @rpath/libwayland-client.0.dylib -current_version 24.0.0 \
    -compatibility_version 24.0.0 -o "$M/libwayland-client.0.dylib" "${objs[@]}" "$LIBSYS"
  $CLANG "${T[@]}" "${INC[@]}" -c "$HERE/src/tirol-window-client.c" -o "$M/tw-client.o"
  $CLANG "${T[@]}" "${INC[@]}" -c "$G/tirol-window-v1-protocol.c" -o "$M/tw-protocol.o"
  $CLANG "${T[@]}" "${INC[@]}" -c "$G/xdg-shell-protocol.c" -o "$M/xdg-shell-protocol.o"
  "${LD[@]}" -dylib -install_name @rpath/libtirol-window.dylib -o "$M/libtirol-window.dylib" \
    "$M/tw-client.o" "$M/tw-protocol.o" "$M/xdg-shell-protocol.o" "$M/libwayland-client.0.dylib" "$LIBSYS"
  $CLANG "${T[@]}" "${INC[@]}" -c "$HERE/tests/probe.c" -o "$M/probe.o"
  "${LD[@]}" -execute -rpath @executable_path -o "$M/probe" "$M/probe.o" "$M/xdg-shell-protocol.o" \
    "$M/libwayland-client.0.dylib" "$M/libtirol-window.dylib" "$LIBSYS"
  echo "macho build OK: $M"
}

gen
case $WHAT in
  host) host ;;
  macho) macho ;;
  all) host; macho ;;
  *) echo "usage: $0 [host|macho|all]" >&2; exit 2 ;;
esac
