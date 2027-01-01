#!/usr/bin/env bash
# Tirol L15-3: run L15's own tools/build.sh (at its pinned commit, in L15_DIR)
# up to and including the Runtimes/Core CMake configure, with two changes
# made by sed so the diff stays visible in logs/l15-build.diff:
#   - SwiftCore_ENABLE_BACKTRACING=OFF -> ON (Apple's vendor cache default)
#   - after L15's sysroot step, run tools/sysroot-ext.sh: this ticket's
#     generated MIG headers, plus kern/cs_blobs.h which the sources need
# and stop before `ninja -C build-core` (this ticket compiles, never links).
# Usage: l15-configure.sh L15_DIR WORK   (L15 work dir: $WORK_L15)
set -euo pipefail
L15=$1; W=$2
out=$L15/tools/build-l153.sh
sed -e 's/-DSwiftCore_ENABLE_BACKTRACING=OFF/-DSwiftCore_ENABLE_BACKTRACING=ON/' \
    -e '/mksysroot.sh" oss sysroot/a "$L153_EXT" "$here/mksysroot.sh" oss sysroot "$L153_GEN"' \
    -e '/^ninja -C build-core/,$d' \
    "$L15/tools/build.sh" > "$out"
chmod +x "$out"
diff -u "$L15/tools/build.sh" "$out" > "$W/logs/l15-build.diff" || true
grep -q 'ENABLE_BACKTRACING=ON' "$out" && grep -q 'L153_EXT' "$out" && ! grep -q '^ninja -C build-core' "$out" ||
  { echo "l15-configure: L15 build.sh no longer matches the expected shape" >&2; exit 1; }
WORK=$WORK_L15 L153_GEN=$W/gen L153_EXT=$(cd "$(dirname "$0")" && pwd)/sysroot-ext.sh "$out"
