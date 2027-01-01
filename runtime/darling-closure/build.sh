#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(mkdir -p "${1:?fresh output directory required}" && cd "$1" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$here"
git -C "../.." archive f8240ddce06d35a904e6fde3f7a890c116bf2394 runtime/libsystem_kernel spec | tar -xC "$scratch"
git show 4ba397a828f0b255803c00224e4f7de4b8b72c3f:runtime/darling-compat/compat.S >"$scratch/compat.S"
cd "$scratch/runtime/libsystem_kernel"
python3 -I - "$out" <<'PY'
import runpy, sys
runpy.run_path("tools/run.py")["build"](sys.argv[1], None)
PY
target=arm64-apple-macos14
clang --target="$target" -c "$scratch/compat.S" -o "$out/compat.o"
clang --target="$target" -c "$here/closure.S" -o "$out/closure.o"
clang --target="$target" -ffreestanding -fno-builtin -fno-stack-protector -mgeneral-regs-only \
  -ffixed-x18 -O2 -c "$here/strings.c" -o "$out/strings.o"
cd "$out"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
  -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1.0.0 \
  -current_version 1.0.0 -o closure.dylib bsd.S.o mach.S.o mig_unsupported.S.o errno.S.o \
  mach_msg.c.o mig.c.o compat.o closure.o strings.o
