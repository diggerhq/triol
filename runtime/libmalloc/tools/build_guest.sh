#!/bin/sh
# Build the L07 EL0 guest image: libmalloc + harness + tests, linked at a fixed address,
# flattened to OUT/guest.bin with its load layout in OUT/guest.layout.
# Usage: build_guest.sh OUT [extra CFLAGS...]   (extra flags select mutants)
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$1"; shift
mkdir -p "$out/obj"
CC="${CC:-clang}"
CFLAGS="--target=aarch64-none-elf -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only
  -fno-pic -fno-stack-protector -fno-exceptions -fno-unwind-tables -fno-asynchronous-unwind-tables
  -O2 -Wall -Wextra -Werror -DL07_GUEST -I$here/src -I$here/harness -I$here/tests"
python3 -I "$here/tools/gen_unsupported.py" "$here/src/unsupported.list" "$out/obj/unsupported.S"
objs=""
for f in src/scalable.c src/nano.c src/zone.c harness/crt.c tests/zones.c tests/wrongzone.c \
         tests/doublefree.c tests/unsupported.c; do
  o="$out/obj/$(echo "$f" | tr / _ | sed "s/\.c$//").o"
  $CC $CFLAGS "$@" -c "$here/$f" -o "$o"
  objs="$objs $o"
done
$CC --target=aarch64-none-elf -c "$here/harness/start.S" -o "$out/obj/start.o"
$CC --target=aarch64-none-elf -c "$out/obj/unsupported.S" -o "$out/obj/unsupported.o"
ld.lld -static -nostdlib --no-pie -T "$here/harness/link.ld" -o "$out/guest.elf" \
  "$out/obj/start.o" $objs "$out/obj/unsupported.o"
llvm-objcopy -O binary "$out/guest.elf" "$out/guest.bin"
python3 -I "$here/tools/layout.py" "$out/guest.elf" > "$out/guest.layout"
