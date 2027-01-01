#!/bin/sh
# Build the L01 QEMU harness. Usage: harness/build.sh OUT [extra cflags]
# OUT/tlv.elf. Needs cargo (repo toolchain, aarch64-unknown-none-softfloat), clang and
# ld.lld (LLVM 21.1.8 tested). The EL1 side is k01/ (Rust: A07 traps, K01 dispatch, F03
# scheduler), built once and cached by cargo. Set GUEST=dir to build the runtime from
# another copy of guest/ (tools/qemu.py does, for mutants).
# K01_FEATURES=feature builds a kernel negative control instead.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?out dir}; shift
guest=${GUEST:-$here/../guest}
mkdir -p "$out"
T="--target=aarch64-none-elf -O2 -ffreestanding -fno-builtin -nostdlib -mstrict-align -mno-outline-atomics -ffixed-x18 -Wall -Wextra -Werror -Wno-unused-command-line-argument"
clang $T -mgeneral-regs-only "$@" -c "$guest/tlv.c" -o "$out/tlv_c.o"
clang $T -I"$guest" -c "$guest/tlv_thunk.S" -o "$out/tlv_thunk.o"
# K01_FEATURES=break-fp-switch builds the kernel negative control (own target dir).
kt="$here/../k01/target${K01_FEATURES:+/neg-$K01_FEATURES}"
cargo build -q --locked --release --target aarch64-unknown-none-softfloat \
  --manifest-path "$here/../k01/Cargo.toml" --target-dir "$kt" ${K01_FEATURES:+--features "$K01_FEATURES"}
k01="$kt/aarch64-unknown-none-softfloat/release/libtirol_tlv_k01.a"
clang $T -mgeneral-regs-only -c "$here/el0.c" -o "$out/el0.o"
clang $T -I"$guest" -c "$here/driver.c" -o "$out/driver.o"
clang $T -c "$here/boot.S" -o "$out/boot.o"
ld.lld -T "$here/link.ld" -o "$out/tlv.elf" "$out/boot.o" "$out/el0.o" "$out/driver.o" \
  "$out/tlv_c.o" "$out/tlv_thunk.o" "$k01"
