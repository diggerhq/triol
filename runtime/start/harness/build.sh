#!/bin/sh
# Build the C05 test harness kernel: OUT/kernel.elf (QEMU virt, loaded at 0x40080000).
# FP/SIMD comes from B08 (kernel/fpsimd: C header and fpsimd.S).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
fp="$here/../../../kernel/fpsimd"
out=$1
KF="--target=aarch64-none-elf -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only -mstrict-align -ffixed-x18 -fno-pic -O1"
clang $KF -I "$fp/include" -c "$here/kernel.c" -o "$out/kernel.o"
clang --target=aarch64-none-elf -c "$here/boot.S" -o "$out/boot.o"
clang --target=aarch64-none-elf -c "$here/enter_el0.S" -o "$out/enter_el0.o"
clang --target=aarch64-none-elf -c "$fp/src/fpsimd.S" -o "$out/fpsimd.o"
target=aarch64-unknown-none-softfloat
cargo build --locked --release --manifest-path "$here/Cargo.toml" --target "$target" \
  --target-dir "$out/el1"
ld.lld --gc-sections -u c05_commpage -T "$here/link.ld" -o "$out/kernel.elf" "$out/boot.o" "$out/kernel.o" "$out/enter_el0.o" "$out/fpsimd.o" "$out/el1/$target/release/libc05_el1.a"
