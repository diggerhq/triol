#!/bin/sh
# Build the L02-1 corpus into OUT (never committed) with clang and ld64.lld.
# Every image is linked twice: -fixup_chains (NAME.chained) and -no_fixup_chains
# (NAME.classic). Usage: fixtures/build.sh OUT
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out/obj"
T=arm64-apple-macos14
CF="--target=$T -O1 -fno-stack-protector -ffreestanding -fno-builtin"
BASE="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign"
DY="-dylib -compatibility_version 1.0.0 -current_version 1.0.0"
o=$out/obj
clang $CF -c "$here/libsys.c" -o "$o/libsys.o"
clang $CF -c "$here/libprov.c" -o "$o/libprov.o"
clang $CF -c "$here/libumbrella.c" -o "$o/libumbrella.o"
clang $CF -c "$here/user.c" -o "$o/user.o"
clang $CF -c "$here/plugin.c" -o "$o/plugin.o"
n=1
while [ $n -le 17 ]; do clang $CF -DN=$n -c "$here/libn.c" -o "$o/lib$n.o"; n=$((n + 1)); done
for mode in chained classic; do
  if [ $mode = chained ]; then F=-fixup_chains; else F=-no_fixup_chains; fi
  # Installed under a private root so ld64.lld finds re-exported libraries by install name.
  r=$o/$mode
  d=$r/usr/lib
  mkdir -p "$d"
  L="-syslibroot $r"
  ld64.lld $BASE $F $L $DY -install_name /usr/lib/libSystem.B.dylib -o "$d/libSystem.B.dylib" "$o/libsys.o"
  ld64.lld $BASE $F $L $DY -install_name /usr/lib/libprov.dylib -o "$d/libprov.dylib" "$o/libprov.o" "$d/libSystem.B.dylib"
  ld64.lld $BASE $F $L $DY -install_name /usr/lib/libumbrella.dylib -o "$d/libumbrella.dylib" "$o/libumbrella.o" \
    -reexport_library "$d/libprov.dylib" "$d/libSystem.B.dylib"
  libs=""
  n=1
  while [ $n -le 17 ]; do
    ld64.lld $BASE $F $L $DY -install_name /usr/lib/lib$n.dylib -o "$d/lib$n.dylib" "$o/lib$n.o" "$d/libSystem.B.dylib"
    if [ $n = 17 ]; then libs="$libs -weak_library $d/lib$n.dylib"; else libs="$libs $d/lib$n.dylib"; fi
    n=$((n + 1))
  done
  ld64.lld $BASE $F $L -pagezero_size 0x4000 -U _prov_missing -o "$d/user" "$o/user.o" \
    "$d/libprov.dylib" "$d/libumbrella.dylib" $libs "$d/libSystem.B.dylib"
  ld64.lld $BASE $F $L -bundle -bundle_loader "$d/user" -o "$d/plugin.bundle" "$o/plugin.o" \
    "$d/libprov.dylib" "$d/libSystem.B.dylib"
  for f in libprov.dylib libumbrella.dylib lib17.dylib user plugin.bundle; do
    cp "$d/$f" "$out/${f%%.*}.$mode"
  done
done
rm -rf "$o"
