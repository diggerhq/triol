#!/bin/sh
# Build every payload B06 embeds into $OUT: A04's success and guard_fault with A04's own
# build script (unchanged), and B06's probe with A04's packer. LLVM only (llvm-mc).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
OUT=${OUT:?set OUT}
mkdir -p "$OUT"
ASM=llvm OUT="$OUT" sh "$ROOT/fixtures/static/build.sh" >/dev/null
llvm-mc -triple=aarch64 -filetype=obj -o "$OUT/probe.o" "$HERE/probe.s"
llvm-objcopy -O binary -j .text "$OUT/probe.o" "$OUT/probe.bin"
if llvm-readobj -r "$OUT/probe.o" | grep -q 'R_AARCH64'; then
  echo "probe: object has relocations" >&2; exit 1
fi
python3 -I "$ROOT/fixtures/static/pack.py" "$OUT/probe.bin" "$OUT/probe.macho"
(cd "$OUT" && sha256sum success.macho guard_fault.macho probe.macho)
