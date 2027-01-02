#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:?absolute output directory}
mkdir -p "$out"
clang --target=arm64-apple-macos14 -std=c11 -D_POSIX_C_SOURCE=200809L -O1 \
  -Wall -Wextra -Werror -c four.c -o "$out/four.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -fixup_chains \
  -o "$out/four" "$out/four.o" link.tbd
