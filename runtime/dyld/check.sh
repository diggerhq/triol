#!/bin/sh
# L02 gate: build the guest dyld, harness kernel and fixtures; run every launch case under
# QEMU and compare with vectors/v0.json; then run the mutants, each of which must fail.
# Needs clang/lld/llvm 21 (ld64.lld) and qemu-system-aarch64 on PATH. No network.
set -eu
# Vectors hold image offsets, so they are pinned to LLVM 21 (apt.llvm.org installs it
# under /usr/lib/llvm-21/bin).
if [ -d /usr/lib/llvm-21/bin ]; then PATH=/usr/lib/llvm-21/bin:$PATH; fi
case "$(clang --version | head -1)" in
  *"version 21."*) ;;
  *) echo "FAIL needs clang/lld 21 (vectors are pinned to LLVM 21 output): $(clang --version | head -1)"; exit 1 ;;
esac
here=$(cd "$(dirname "$0")" && pwd)
out=${L02_OUT:-$here/out}
python3 "$here/tools/run.py" --out "$out/run" --timeout 60
if [ "${L02_SKIP_MUTANTS:-}" = 1 ]; then exit 0; fi
python3 "$here/tools/mutants.py" --out "$out/mutants"
