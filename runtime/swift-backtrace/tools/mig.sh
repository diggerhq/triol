#!/bin/sh
# Tirol L15-3: build bootstrap_cmds' migcom on a Linux host and run it over
# xnu's public .defs for arm64 Darwin. Original (Apache-2.0).
# Usage: tools/mig.sh WORK
#   WORK/src/bootstrap_cmds  I01 import of bootstrap_cmds (tools/build.sh)
#   WORK/src/xnu             pinned xnu tree (osfmk/mach, libsyscall/mach)
# Writes WORK/migcom, WORK/gen/include/mach/*.h, WORK/gen/user/*User.c.
# Controls (check.sh): MIG_DEFS_DIR replaces osfmk/mach, MIG_GEN the output dir.
# Needs: cc (clang), bison, flex.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
W=$(cd "$1" && pwd)
S=$W/src/bootstrap_cmds/migcom.tproj
X=$W/src/xnu
VER=$(awk -F'\t' '$1=="mig"{print $4}' "$here/pins.tsv")
CC=${CC:-clang}

# 1. migcom. Sources as in bootstrap_cmds' Xcode target (handler.c is not in it).
b=$W/migcom.build; rm -rf "$b"; mkdir -p "$b"
bison -y -d -o "$b/y.tab.c" "$S/parser.y"
flex -o "$b/lexxer.c" "$S/lexxer.l"
for f in error global header mig routine server statement string type user utils; do
  echo "$S/$f.c"
done > "$b/srcs"
echo "$b/y.tab.c" >> "$b/srcs"; echo "$b/lexxer.c" >> "$b/srcs"
while read -r f; do
  $CC -std=gnu11 -O1 -w -c -I "$S" -I "$b" -I "$here/host" -DMIG_VERSION="\"$VER\"" "$f" \
    -o "$b/$(basename "$f" .c).o"
done < "$b/srcs"
$CC "$b"/*.o -o "$W/migcom"

# 2. Headers and user stubs. The public set is Libsyscall's MIGS list
#    (xnu libsyscall/xcodescripts/mach_install_mig.sh, macOS), plus mach_exc.
#    Same defines as Libsyscall (-DLIBSYSCALL_INTERFACE, -novouchers); the
#    preprocessor targets arm64-apple-macosx instead of mig.sh's -arch.
gen=${MIG_GEN:-$W/gen}; rm -rf "$gen"; mkdir -p "$gen/include/mach" "$gen/user" "$gen/cpp"
HEADERS="clock clock_priv clock_reply exc host_priv host_security mach_eventlink mach_host
 mach_port mach_voucher memory_entry processor processor_set task thread_act vm_map mach_vm mach_exc"
STUBS=${MIG_STUBS:-"mach_exc task thread_act mach_vm"}
DEFS=${MIG_DEFS_DIR:-$X/osfmk/mach}
mig1() { # name header user
  $CC -E -x c -target arm64-apple-macosx -nostdinc -D__MACH30__ -DLIBSYSCALL_INTERFACE \
    -I "$DEFS" -I "$X/osfmk" "$DEFS/$1.defs" > "$gen/cpp/$1.i"
  "$W/migcom" -novouchers -header "$2" -user "$3" -server /dev/null -sheader /dev/null \
    < "$gen/cpp/$1.i" 2> "$gen/cpp/$1.log" || { cat "$gen/cpp/$1.log" >&2; exit 1; }
}
for n in $HEADERS; do
  u=/dev/null
  case " $STUBS " in *" $n "*) u=$gen/user/${n}User.c ;; esac
  mig1 "$n" "$gen/include/mach/$n.h" "$u"
done
echo "mig: $(ls "$gen/include/mach" | wc -l) headers, $(ls "$gen/user" | wc -l) user stubs in $gen"
