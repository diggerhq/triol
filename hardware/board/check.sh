#!/bin/sh
# H01 hardware/board checks. Usage: hardware/board/check.sh [OUTDIR]
# Needs python3, clang, ld.lld, llvm-objcopy, mtools, qemu-system-aarch64 and
# U-Boot's qemu_arm64 build (Debian: u-boot-qemu; override with UBOOT=...).
# Set H01_HOST_ONLY=1 to skip the QEMU cases; the script then says so and
# exits 3 so a skipped guest run can never read as a pass.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/build}
python3 -I "$here/check.py" unit
python3 -I "$here/select.py" --selftest
python3 -I "$here/select.py"
if [ "${H01_HOST_ONLY:-0}" = 1 ]; then
  echo "H01: host checks ok; guest cases SKIPPED (H01_HOST_ONLY=1)"
  exit 3
fi
python3 -I "$here/check.py" guest "$out"
python3 -I "$here/check.py" media "$out/media"
