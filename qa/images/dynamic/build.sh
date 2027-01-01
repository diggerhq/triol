#!/bin/sh
# Build two real dynamic arm64 executables with LLVM (llvm-mc + ld64.lld), no SDK:
#   nolib.exe  LC_MAIN + LC_LOAD_DYLINKER, MH_PIE|MH_DYLDLINK, no dylib
#   dylib.exe  the same plus LC_LOAD_DYLIB of a self-built libb04.dylib
# Usage: dynamic/build.sh OUTDIR. Outputs are not committed.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
MC=${LLVM_MC:-llvm-mc}
LD=${LD64:-ld64.lld}
pv="-arch arm64 -platform_version macos 11.0 11.0"
$MC -triple arm64-apple-macos11 -filetype=obj "$here/main.s" -o "$out/main.o"
$MC -triple arm64-apple-macos11 -filetype=obj "$here/answer.s" -o "$out/answer.o"
# shellcheck disable=SC2086
$LD $pv -dylib -install_name @rpath/libb04.dylib -o "$out/libb04.dylib" "$out/answer.o"
# shellcheck disable=SC2086
$LD $pv -fixup_chains -e _main -o "$out/dylib.exe" "$out/main.o" "$out/libb04.dylib"
# nolib: main calls a local copy instead of the import
cat "$here/main.s" "$here/answer.s" > "$out/nolib.s"
$MC -triple arm64-apple-macos11 -filetype=obj "$out/nolib.s" -o "$out/nolib.o"
# shellcheck disable=SC2086
$LD $pv -e _main -o "$out/nolib.exe" "$out/nolib.o"
cd "$out" && sha256sum nolib.exe dylib.exe
