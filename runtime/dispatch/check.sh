#!/usr/bin/env bash
# R02 check: build libdispatch (Mach-O dylib + guest objects), check its exports and
# imports against vectors/interfaces.json, run the 18 test programs on the K01-based QEMU
# guest over 100 seeds each, then the negative control: with a workqueue pool capped at
# one thread, dispatch_concur must deadlock (ALL_BLOCKED, timeout); and the mutant control:
# with pump()'s barrier wait removed, dispatch_barrier must fail. Exit 0 = pass.
# Needs: python3, clang + ld64.lld + ld.lld + llvm-nm + llvm-objdump (LLVM 19 tested),
# qemu-system-aarch64, rustup toolchain 1.90.0 with target aarch64-unknown-none-softfloat.
set -euo pipefail
cd "$(dirname "$0")"
python3 -I tools/run.py --out build/run
python3 -I tools/run.py --out build/neg --wq-one --timeout 30
python3 -I tools/run.py --out build/mutant --mutant no-barrier-wait
echo "R02 CHECK PASS"
