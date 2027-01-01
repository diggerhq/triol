#!/usr/bin/env bash
# Tirol L15-3: compile Swift's runtime backtracing sources (-c, no link) with
# the exact commands L15's Runtimes/Core configure produced, then compile the
# generated user stubs for arm64-apple-macosx against the same sysroot.
# Usage: compile.sh WORK
set -euo pipefail
W=$(cd "$1" && pwd); B=$W/l15work/build-core; O=$W/obj
rm -rf "$O"; mkdir -p "$O"
# Sources CMake adds when SwiftCore_ENABLE_BACKTRACING is on
# (swift Runtimes/Core/runtime/CMakeLists.txt); the Linux and Windows crash
# handlers compile to nothing on Darwin but are built as upstream does.
SRCS="Backtrace.cpp BacktraceUtils.cpp CrashHandlerMacOS.cpp CrashHandlerLinux.cpp CrashHandlerWindows.cpp"
targets=()
for s in $SRCS; do
  t=$(ninja -C "$B" -t targets all | cut -d: -f1 | grep -E "/${s//./\\.}\\.o\$" | head -1 || true)
  [ -n "$t" ] || { echo "no ninja target for $s (backtracing not configured?)" >&2; exit 1; }
  targets+=("$t")
done
ninja -C "$B" -t commands "${targets[@]}" | grep -- ' -c ' | grep -E "($(echo $SRCS | tr ' ' '|'))" > "$W/logs/compile-commands.txt" || true
ninja -C "$B" "${targets[@]}" > "$W/logs/compile.log" 2>&1 || { tail -40 "$W/logs/compile.log"; exit 1; }
for t in "${targets[@]}"; do cp "$B/$t" "$O/"; done
# User stubs: same compiler, target and sysroot as the runtime objects; each
# includes its header by "name.h", so the header directory is on -I.
TC=$W/l15work/tc/usr/bin
for u in "$W"/gen/user/*User.c; do
  "$TC/clang" -target arm64-apple-macosx27.0 -isysroot "$W/l15work/sysroot" -I "$W/gen/include/mach" -O2 -Wall -Werror -c "$u" \
    -o "$O/$(basename "$u" .c).o" 2>> "$W/logs/stubs.log" || { cat "$W/logs/stubs.log"; exit 1; }
done
ls "$O"
