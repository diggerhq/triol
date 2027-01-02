#!/bin/sh
# Build the C05 test harness kernel: OUT/kernel.elf (QEMU virt, loaded at 0x40080000).
# FP/SIMD comes from B08 (kernel/fpsimd: C header and fpsimd.S).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
fp="$here/../../../kernel/fpsimd"
out=$1
KF="--target=aarch64-none-elf -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only -mstrict-align -ffixed-x18 -fno-pic -O1"
if [ "${C05_SERIAL_STDIN:-0}" = 1 ]; then KF="$KF -DC05_SERIAL_STDIN"; fi
if [ "${C05_CHILD_WORKER:-0}" = 1 ]; then
  C05_SINGLE_CHILD=1
  KF="$KF -DC05_CHILD_WORKER -DC05_WORKER"
fi
if [ "${C05_CHILD_KQUEUE:-0}" = 1 ]; then
  C05_SINGLE_CHILD=1
  KF="$KF -DC05_CHILD_KQUEUE"
fi
if [ "${C05_EXT2:-0}" = 1 ]; then C05_SINGLE_CHILD=1; fi
if [ -n "${C05_BOOTSTRAP_SECOND_SERVICE:-}" ] && [ -z "${C05_BOOTSTRAP_SERVICE:-}" ]; then
  echo "C05_BOOTSTRAP_SECOND_SERVICE requires C05_BOOTSTRAP_SERVICE" >&2
  exit 1
fi
if [ -n "${C05_BOOTSTRAP_SERVICE:-}" ]; then
  C05_SINGLE_CHILD=1
  KF="$KF -DC05_BOOTSTRAP"
fi
if [ "${C05_SINGLE_CHILD:-0}" = 1 ]; then KF="$KF -DC05_SINGLE_CHILD"; fi
if [ "${C05_EXT2:-0}" = 1 ]; then KF="$KF -DC05_EXT2"; fi
if [ "${C05_DISPLAY_INPUT:-0}" = 1 ]; then
  [ "${C05_DISPLAY:-0}" = 1 ] || { echo "display input requires C05_DISPLAY=1" >&2; exit 1; }
  KF="$KF -DC05_DISPLAY_INPUT"
fi
if [ "${C05_WORKER:-0}" = 1 ]; then C05_UNIX=1; KF="$KF -DC05_WORKER"; fi
if [ "${C05_DISPLAY:-0}" = 1 ]; then C05_UNIX=1; KF="$KF -DC05_DISPLAY"; fi
if [ "${C05_UNIX:-0}" = 1 ]; then
  [ "${C05_SINGLE_CHILD:-0}" != 1 ] && [ "${C05_SERIAL_STDIN:-0}" != 1 ] || { echo "Unix profile needs one task and no serial input" >&2; exit 1; }
  KF="$KF -DC05_UNIX"
fi
clang $KF -I "$fp/include" -c "$here/kernel.c" -o "$out/kernel.o"
clang --target=aarch64-none-elf -c "$here/boot.S" -o "$out/boot.o"
clang --target=aarch64-none-elf -c "$here/enter_el0.S" -o "$out/enter_el0.o"
clang --target=aarch64-none-elf -c "$fp/src/fpsimd.S" -o "$out/fpsimd.o"
target=aarch64-unknown-none-softfloat
# Rust embeds source locations in panic paths, including in release .rodata.
root=$(cd "$here/../../.." && pwd -P)
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$root=/triol"
set --
if [ "${C05_SAMPLE_FILES:-0}" = 1 ]; then set -- --features sample-files; fi
if [ "${C05_SERIAL_STDIN:-0}" = 1 ]; then set -- "$@" --features serial-stdin; fi
if [ "${C05_CHILD_DISPATCH:-0}" = 1 ]; then
  [ "${C05_CHILD_WORKER:-0}" = 1 ] && [ "${C05_CHILD_KQUEUE:-0}" = 1 ] || {
    echo "child dispatch requires child worker and kqueue" >&2
    exit 1
  }
  set -- "$@" --features child-dispatch
fi
if [ "${C05_CHILD_KQUEUE:-0}" = 1 ]; then set -- "$@" --features child-kqueue; fi
if [ "${C05_SINGLE_CHILD:-0}" = 1 ]; then set -- "$@" --features single-child; fi
if [ "${C05_EXT2:-0}" = 1 ]; then set -- "$@" --features ext2; fi
if [ "${C05_CHILD_WORKER:-0}" = 1 ]; then set -- "$@" --features child-worker; fi
if [ "${C05_WORKER:-0}" = 1 ]; then set -- "$@" --features worker; fi
if [ "${C05_UNIX:-0}" = 1 ]; then set -- "$@" --features unix; fi
if [ "${C05_DISPLAY:-0}" = 1 ]; then set -- "$@" --features display; fi
if [ "${C05_DISPLAY_INPUT:-0}" = 1 ]; then set -- "$@" --features display-input; fi
cargo build "$@" --locked --release --manifest-path "$here/Cargo.toml" --target "$target" \
  --target-dir "$out/el1"
# Other fixtures link kernel.c alone, so its Rust references are weak.
# Force archive extraction here even when Rust changes codegen units.
set -- -uc05_commpage -uc05_thread_init -uc05_self_trap -uc05_entropy -uc05_sysctl -uc05_rpc \
  -uC05_PORTS -uC05_FILES -uc05_close -uc05_output -uc05_file
if [ "${C05_SAMPLE_FILES:-0}" = 1 ]; then set -- "$@" -uc05_seed; fi
stack=0x40000
if [ "${C05_UNIX:-0}" = 1 ]; then stack=0x800000; fi
ld.lld --defsym=EL1_STACK=$stack --gc-sections "$@" -T "$here/link.ld" -o "$out/kernel.elf" "$out/boot.o" "$out/kernel.o" "$out/enter_el0.o" "$out/fpsimd.o" "$out/el1/$target/release/libc05_el1.a"
llvm-nm --defined-only "$out/kernel.elf" > "$out/kernel.symbols"
for flag in "$@"; do
  grep -q " ${flag#-u}$" "$out/kernel.symbols" || { echo "missing ${flag#-u}" >&2; exit 1; }
done
# Retain the ELF for QEMU and symbols, compare its flat image across worktrees.
llvm-objcopy -O binary "$out/kernel.elf" "$out/kernel.bin"
