#!/usr/bin/env bash
# L04 check: generate from facts, build, inspect, round-trip against the facts and A02,
# guest run in QEMU at two slides, then the planted-bug negative controls. Exit 0 = pass.
# Needs: python3, clang + ld64.lld + ld.lld + llvm-objdump + llvm-nm (LLVM 21 tested),
# qemu-system-aarch64. Reuses runtime/libsystem/harness/boot.S (C04) by path.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p build
clang -std=c11 -Wall -Wextra -Werror -Isrc tests/spawn.c -o build/test-spawn
build/test-spawn
python3 -I tools/run.py --legacy --out build/legacy
python3 -I tools/run.py --out build
python3 -I tools/mutants.py --out build/mutants
