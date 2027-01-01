#!/bin/sh
# L05: grade a finished build in WORK and write WORK/evidence/.
# Uses the L05-2 oracle (runtime/libc-abi) from this checkout, or from the
# pinned L05-2 commit while that PR is unmerged.
set -eu
HERE=$(cd "$(dirname "$0")/.." && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=$(cd "$1" && pwd)
L05_2=e214f1b5da130a5d854ca36b01f553e00240628d
ABI=$ROOT/runtime/libc-abi
if [ ! -f "$ABI/tools/check.py" ]; then
  ABI=$WORK/libc-abi
  rm -rf "$ABI"; mkdir -p "$ABI"
  git -C "$ROOT" fetch -q origin "$L05_2"
  git -C "$ROOT" archive "$L05_2" runtime/libc-abi | tar -x -C "$ABI" --strip-components=2
fi
OUT=$WORK/evidence
rm -rf "$OUT"; mkdir -p "$OUT"
cp -r "$HERE/tools" "$WORK/tools"
cp "$ROOT/research/v2-demand/matrix.tsv" "$WORK/demand.tsv"
SDK=/src/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include
BSDK=/bld/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include
C=/bld/src/external/libc/libsystem_c.dylib
podman run --rm -v "$WORK/darling:/src" -v "$WORK/bld:/bld" -v "$WORK:/w" -v "$ABI:/abi" \
  tirol-l05-darling sh -c "
  sh /w/tools/grade.sh /abi /w/evidence $SDK $BSDK -- $C \
    /bld/src/external/xnu/darling/src/libsystem_kernel/libsystem_kernel.dylib \
    /bld/src/external/syslog/libsystem_asl.tproj/libsystem_asl.dylib > /w/evidence/grade.txt
  llvm-nm -g $C > /w/evidence/libsystem_c.nm
  python3 -I /w/tools/abi.py $C /w/evidence/libsystem_c.nm --demand=/w/demand.tsv > /w/evidence/abi.txt || true
  python3 -I /w/tools/abi.py $C /w/evidence/libsystem_c.nm --demand=/w/demand.tsv --json > /w/evidence/abi.json || true
  clang --version | head -1 > /w/evidence/clang.txt"
cat "$OUT/grade.txt" "$OUT/abi.txt"
grep -q '^positive: rc=0' "$OUT/grade.txt" && grep -q '^negative: rc=1' "$OUT/grade.txt" && ! grep -q '^FAIL' "$OUT/abi.txt"
