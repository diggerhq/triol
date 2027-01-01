#!/bin/sh
# Build the guest dyld: OUT/dyld (MH_DYLIB, install name /usr/lib/dyld).
# Refuses an image that would need fixups: dyld runs before anything could apply them.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# DYLD_GUEST_SRC: an alternative dyld.c (tools/mutants.py builds mutated copies).
src=${DYLD_GUEST_SRC:-$here/dyld.c}
out=$1
T=arm64-apple-macos14
CF="--target=$T -O1 -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only -ffixed-x18 -fno-stack-protector -fno-unwind-tables -fno-asynchronous-unwind-tables -Wall -Wextra -Werror ${DYLD_CFLAGS:-}"
clang $CF -c "$src" -o "$out/dyld.o"
clang --target=$T -c "$here/dyld.S" -o "$out/dyld_s.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -dylib -install_name /usr/lib/dyld \
  -compatibility_version 1.0.0 -current_version 1.0.0 -no_adhoc_codesign \
  -no_function_starts -no_data_in_code_info -no_fixup_chains \
  -exported_symbols_list "$here/exports.txt" -o "$out/dyld" "$out/dyld_s.o" "$out/dyld.o"
fix=$(llvm-objdump --macho --rebase --bind --lazy-bind --weak-bind "$out/dyld" | grep -cE '^__(DATA|TEXT)' || true)
if [ "$fix" != 0 ]; then
  echo "dyld needs $fix fixups; it must be position-independent without them" >&2
  llvm-objdump --macho --rebase --bind --lazy-bind "$out/dyld" >&2
  exit 1
fi
