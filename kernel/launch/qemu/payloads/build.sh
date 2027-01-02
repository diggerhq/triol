#!/bin/sh
# Build the payloads the F08-4 kernel embeds into $OUT: A04's success with A04's own build
# script (unchanged) and F08-4's tsd probe with A04's packer. LLVM only (llvm-mc).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
OUT=${OUT:?set OUT}
mkdir -p "$OUT"
ASM=llvm OUT="$OUT" sh "$ROOT/fixtures/static/build.sh" >/dev/null
llvm-mc -triple=aarch64 -filetype=obj -o "$OUT/tsd.o" "$HERE/tsd.s"
llvm-objcopy -O binary -j .text "$OUT/tsd.o" "$OUT/tsd.bin"
if llvm-readobj -r "$OUT/tsd.o" | grep -q 'R_AARCH64'; then
  echo "tsd: object has relocations" >&2; exit 1
fi
python3 -I "$ROOT/fixtures/static/pack.py" "$OUT/tsd.bin" "$OUT/tsd.macho"
(cd "$OUT" && sha256sum success.macho tsd.macho)
