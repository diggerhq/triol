#!/bin/sh
# Tirol L15-3: what L15's header-only sysroot lacks for the backtracing
# sources, added after L15's mksysroot.sh (called from l15-configure.sh).
#   - this ticket's MIG-generated headers -> usr/include/mach/
#   - xnu osfmk/kern/cs_blobs.h -> usr/include/kern/ (sys/codesign.h includes
#     it; Backtrace.cpp includes sys/codesign.h), unifdef'd with the same
#     public flag set L15's mksysroot.sh uses (read from that script).
# Usage: sysroot-ext.sh MKSYSROOT_SH OSS_DIR SYSROOT GEN
set -eu
mk=$1; oss=$2; inc=$3/usr/include; gen=$4
cp "$gen"/include/mach/*.h "$inc/mach/"
flags=$(sed -n '/^XNU_UNIFDEF="/,/"$/p' "$mk" | tr -d '\\\n' | sed 's/^XNU_UNIFDEF="//; s/"$//')
case $flags in *-UKERNEL_PRIVATE*-DXNU_PLATFORM_MacOSX*|*-DXNU_PLATFORM_MacOSX*-UKERNEL_PRIVATE*) ;;
  *) echo "sysroot-ext: cannot read XNU_UNIFDEF from $mk" >&2; exit 1 ;; esac
mkdir -p "$inc/kern"
# unifdef exits 1 when it changed something, 2 on error
unifdef $flags "$oss/xnu/osfmk/kern/cs_blobs.h" > "$inc/kern/cs_blobs.h" || [ $? -ne 2 ]
