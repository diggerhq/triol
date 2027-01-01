#!/bin/sh
# Build the C05 test harness kernel: OUT/kernel.elf (QEMU virt, loaded at 0x40080000).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
KF="--target=aarch64-none-elf -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only -mstrict-align -ffixed-x18 -fno-pic -O1"
clang $KF -c "$here/kernel.c" -o "$out/kernel.o"
clang --target=aarch64-none-elf -c "$here/boot.S" -o "$out/boot.o"
clang --target=aarch64-none-elf -c "$here/../stubs/b05_task.S" -o "$out/b05_task.o"
ld.lld -T "$here/link.ld" -o "$out/kernel.elf" "$out/boot.o" "$out/kernel.o" "$out/b05_task.o"
