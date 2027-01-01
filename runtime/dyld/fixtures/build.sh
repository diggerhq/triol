#!/bin/sh
# Build the L02 fixtures. Usage: fixtures/build.sh OUT
# For each fixup format V in {chained, classic} writes the app bundle tree under OUT/V/root
# (paths as the guest sees them) plus the negative-control variants under OUT/V/neg.
# Needs clang and ld64.lld (LLVM 21.1.8 tested). The 64_OFFSET chained variant is made
# from OUT/chained by tools/chain64offset.py (run.py does it).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tlv="$here/../../tlv/guest"
out=$1
T=arm64-apple-macos14
CF="--target=$T -O1 -ffreestanding -fno-builtin -nostdlib -fno-stack-protector -fno-unwind-tables -fno-asynchronous-unwind-tables -ffixed-x18 -Wall -Wextra -Werror -I$here"
LD="ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_adhoc_codesign"
APP=Applications/Demo.app/Contents

o="$out/obj"
mkdir -p "$o/sdk/usr/lib/system"
cp "$here/libdyld.tbd" "$o/sdk/usr/lib/system/libdyld.tbd" # lld finds libSystem's re-export here
clang $CF -mgeneral-regs-only -c "$here/libsystem.c" -o "$o/libsystem.o"
clang $CF -mgeneral-regs-only -mno-outline-atomics -c "$tlv/tlv.c" -o "$o/tlv_c.o"
clang --target=$T -I"$tlv" -c "$tlv/tlv_thunk.S" -o "$o/tlv_thunk.o"
for f in inner umbrella interpose helper helper2 broken plugin objcplugin main; do clang $CF -c "$here/$f.c" -o "$o/$f.o"; done
clang $CF -DWITH_HELPER2 -c "$here/helper.c" -o "$o/helper_h2.o"
clang $CF -DDROP_INNER_VALUE -c "$here/inner.c" -o "$o/inner_noval.o"
clang $CF -DDROP_INNER_NAME -c "$here/inner.c" -o "$o/inner_noname.o"

for v in chained classic; do
  if [ $v = chained ]; then FX=-fixup_chains; else FX=-no_fixup_chains; fi
  r="$out/$v/root"
  n="$out/$v/neg"
  fw="$r/$APP/Frameworks"
  pl="$r/$APP/PlugIns/Plugin.bundle/Contents/MacOS"
  op="$r/$APP/PlugIns/ObjcPlugin.bundle/Contents/MacOS"
  mkdir -p "$op"
  mkdir -p "$r/usr/lib" "$fw/Umbrella.framework" "$fw/Inner.framework" "$pl" "$r/$APP/MacOS" "$n"
  L="$LD $FX -syslibroot $o/sdk"
  $L -dylib -install_name /usr/lib/libSystem.B.dylib -current_version 1.0.0 \
    -reexport_library "$here/libdyld.tbd" -o "$r/usr/lib/libSystem.B.dylib" \
    "$o/libsystem.o" "$o/tlv_c.o" "$o/tlv_thunk.o"
  sys="$r/usr/lib/libSystem.B.dylib"
  cp "$sys" "$o/sdk/usr/lib/" # a flat-namespace link walks every dependency's dependencies
  $L -dylib -install_name @rpath/Inner.framework/Inner -o "$fw/Inner.framework/Inner" "$o/inner.o" "$sys"
  $L -dylib -install_name @rpath/Inner.framework/Inner -o "$n/Inner.noval" "$o/inner_noval.o" "$sys"
  $L -dylib -install_name @rpath/Inner.framework/Inner -o "$n/Inner.noname" "$o/inner_noname.o" "$sys"
  $L -dylib -install_name @rpath/Umbrella.framework/Umbrella -rpath @loader_path/.. -o "$fw/Umbrella.framework/Umbrella" \
    "$o/umbrella.o" -reexport_library "$fw/Inner.framework/Inner" "$sys"
  umb="$fw/Umbrella.framework/Umbrella"
  $L -dylib -install_name @rpath/libinterpose.dylib -o "$fw/libinterpose.dylib" "$o/interpose.o" "$umb" "$sys"
  $L -dylib -install_name @loader_path/libhelper.dylib -o "$pl/libhelper.dylib" "$o/helper.o" "$sys"
  $L -bundle -flat_namespace -undefined dynamic_lookup -o "$pl/Plugin" "$o/plugin.o" "$pl/libhelper.dylib"
  $L -dylib -install_name @rpath/libhelper2.dylib -o "$op/libhelper2.dylib" "$o/helper2.o"
  $L -dylib -install_name @loader_path/libhelper.dylib -o "$op/libhelper.dylib" "$o/helper_h2.o" "$op/libhelper2.dylib" "$sys"
  mkdir -p "$r/$APP/PlugIns/Broken.bundle/Contents/MacOS"
  $L -bundle -o "$r/$APP/PlugIns/Broken.bundle/Contents/MacOS/Broken" "$o/broken.o" "$here/libgone.tbd" "$sys"
  $L -bundle -rpath @loader_path -o "$op/ObjcPlugin" "$o/objcplugin.o" "$op/libhelper.dylib" "$sys"
  $L -execute -e _main -rpath @executable_path/../Nope -rpath @executable_path/../Frameworks \
    -o "$r/$APP/MacOS/Demo" "$o/main.o" "$umb" "$fw/libinterpose.dylib" "$sys" \
    -weak_library "$here/libgone.tbd"
done
