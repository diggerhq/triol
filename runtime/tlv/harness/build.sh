#!/bin/sh
# Build the L01 QEMU harness. Usage: harness/build.sh OUT [extra cflags]
# OUT/tlv.elf. Needs clang and ld.lld (LLVM 21.1.8 tested). Set GUEST=dir to build the
# runtime from another copy of guest/ (mutants.py does).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?out dir}; shift
guest=${GUEST:-$here/../guest}
mkdir -p "$out"
T="--target=aarch64-none-elf -O2 -ffreestanding -fno-builtin -nostdlib -mstrict-align -mno-outline-atomics -ffixed-x18 -Wall -Wextra -Werror -Wno-unused-command-line-argument"
clang $T -mgeneral-regs-only "$@" -c "$guest/tlv.c" -o "$out/tlv_c.o"
clang $T -I"$guest" -c "$guest/tlv_thunk.S" -o "$out/tlv_thunk.o"
clang $T -mgeneral-regs-only -c "$here/kernel.c" -o "$out/kernel.o"
clang $T -I"$guest" -c "$here/driver.c" -o "$out/driver.o"
clang $T -c "$here/boot.S" -o "$out/boot.o"
ld.lld -T "$here/link.ld" -o "$out/tlv.elf" "$out/boot.o" "$out/kernel.o" "$out/driver.o" "$out/tlv_c.o" "$out/tlv_thunk.o"
