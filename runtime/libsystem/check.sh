#!/usr/bin/env bash
# C04 check: build, inspect, plan (A12 tplan), guest run in QEMU at two slides, inventory,
# then the planted-bug negative controls. Exit 0 = pass. Run from anywhere.
# Needs: python3, clang + ld64.lld + ld.lld + llvm-objdump + llvm-nm (LLVM 21 tested),
# qemu-system-aarch64 (11.1.2 tested), cargo (builds runtime/plan's tplan).
set -euo pipefail
cd "$(dirname "$0")"
python3 -I tools/run.py --out build
python3 -I tests/stack.py
sh tests/tlv.sh
python3 -I mutants.py
