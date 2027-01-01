#!/bin/sh
# Build the A04 fixtures into $OUT (default: fixtures/static/build, git-ignored).
# ASM=gnu (default) uses GNU as + objcopy; ASM=llvm uses llvm-mc + llvm-objcopy.
# Fails if the object has any relocation (the code must be self-contained).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-$HERE/build}
ASM=${ASM:-gnu}
GNU_PREFIX=${GNU_PREFIX:-aarch64-unknown-linux-gnu-}
mkdir -p "$OUT"
for name in success guard_fault; do
  case $ASM in
    gnu)  "${GNU_PREFIX}as" -o "$OUT/$name.o" "$HERE/src/$name.s"
          "${GNU_PREFIX}objcopy" -O binary -j .text "$OUT/$name.o" "$OUT/$name.bin" ;;
    llvm) llvm-mc -triple=aarch64 -filetype=obj -o "$OUT/$name.o" "$HERE/src/$name.s"
          llvm-objcopy -O binary -j .text "$OUT/$name.o" "$OUT/$name.bin" ;;
    *) echo "unknown ASM=$ASM" >&2; exit 2 ;;
  esac
  if llvm-readobj -r "$OUT/$name.o" | grep -q 'R_AARCH64'; then
    echo "$name: object has relocations" >&2; exit 1
  fi
  python3 "$HERE/pack.py" "$OUT/$name.bin" "$OUT/$name.macho"
done
(cd "$OUT" && sha256sum success.macho guard_fault.macho)
