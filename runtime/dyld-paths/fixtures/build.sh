#!/usr/bin/env bash
# Builds the L02-2 load-chain fixtures: thin arm64 Mach-O images made with clang + ld64.lld from
# the original sources in this directory, laid out as two store trees:
#   $OUT/good  app, @rpath framework (versioned, symlinked), umbrella with a re-exported
#              sub-framework, a dlopen plugin, /usr/lib/libv.dylib (compat 2.0.0)
#   $OUT/neg   the same, but /usr/lib/libv.dylib is an older build with compat 1.0.0
# No SDK or libSystem: every image is -nostdlib and the app's entry is its own symbol.
# Usage: OUT=<dir> fixtures/build.sh   (needs clang and ld64.lld, LLVM >= 17)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:?set OUT}
CC=${CC:-clang}
LD=${LD64:-ld64.lld}
T="-target arm64-apple-macos13 -ffreestanding -fno-builtin -O1"
obj="$OUT/obj"; rm -rf "$OUT"; mkdir -p "$obj"
cc() { "$CC" $T -c "$here/$1" -o "$obj/$2.o" -DNAME="$2" ${3:-}; }
ldd() { # ldd <out> <obj> [ld64 args...]
  local o=$1 ob=$2; shift 2; mkdir -p "$(dirname "$o")"
  "$LD" -arch arm64 -platform_version macos 13.0 13.0 -o "$o" "$obj/$ob.o" "$@"
}
for n in helper kit sub umbrella plug plugin v; do cc unit.c "$n"; done
cc unit.c app -DENTRY
G="$OUT/good"
C="$G/Applications/Demo.app/Contents"
FW="$C/Frameworks"
K="$FW/Kit.framework"
U="$G/Library/Frameworks/Umbrella.framework/Versions/A"
S="$U/Frameworks/Sub.framework/Versions/A/Sub"

ldd "$FW/libhelper.dylib" helper -dylib -install_name @rpath/libhelper.dylib
ldd "$K/Versions/A/Kit" kit -dylib -install_name @rpath/Kit.framework/Versions/A/Kit \
  -compatibility_version 1.0 -current_version 1.2 -rpath @loader_path/Frameworks \
  "$FW/libhelper.dylib"
ln -s A "$K/Versions/Current"; ln -s Versions/Current/Kit "$K/Kit"
ldd "$S" sub -dylib -install_name @loader_path/Frameworks/Sub.framework/Versions/A/Sub
ldd "$U/Umbrella" umbrella -dylib \
  -install_name /Library/Frameworks/Umbrella.framework/Versions/A/Umbrella -reexport_library "$S"
ldd "$G/usr/lib/libv.dylib" v -dylib -install_name /usr/lib/libv.dylib \
  -compatibility_version 2.0 -current_version 2.1
P="$C/PlugIns/P.bundle/Contents"
ldd "$P/Frameworks/libplug.dylib" plug -dylib -install_name @rpath/libplug.dylib \
  "$FW/libhelper.dylib"
ldd "$P/MacOS/P" plugin -bundle -rpath @loader_path/../Frameworks "$P/Frameworks/libplug.dylib" \
  "$K/Versions/A/Kit"
ldd "$C/MacOS/Demo" app -execute -e _entry -rpath @executable_path/../Frameworks \
  "$K/Versions/A/Kit" "$U/Umbrella" "$G/usr/lib/libv.dylib"

# Negative store: the app stays linked against libv compat 2.0; the installed libv is older.
cp -a "$G" "$OUT/neg"
ldd "$OUT/neg/usr/lib/libv.dylib" v -dylib -install_name /usr/lib/libv.dylib \
  -compatibility_version 1.0 -current_version 1.5
echo "built $OUT/good and $OUT/neg"
