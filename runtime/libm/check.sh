#!/usr/bin/env bash
# L12 check: build the libm dylib twice, inspect it, generate 10^5 MPFR reference inputs per
# function, run them on the library bytes in QEMU, grade against facts/ulp.json and the pins
# in vectors/v0.json, then the planted-rounding-bug negative controls. Exit 0 = pass.
# Needs: python3 with gmpy2 (apt python3-gmpy2), clang + ld64.lld + ld.lld + llvm-objdump +
# llvm-nm, qemu-system-aarch64. Reuses runtime/libsystem/harness/boot.S (C04) by path.
# L12_PY overrides the interpreter (default "python3 -I"), e.g. when gmpy2 is on PYTHONPATH.
set -euo pipefail
cd "$(dirname "$0")"
PY=${L12_PY:-python3 -I}
$PY tools/run.py --out build
$PY tools/mutants.py --out build/mutants
