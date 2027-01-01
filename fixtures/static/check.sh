#!/bin/sh
# A04 check: build with both assemblers, inspect with LLVM + GNU tools, run the emulator tests.
# Needs: GNU binutils for aarch64 (as, objcopy, objdump), LLVM (llvm-mc, llvm-objcopy,
# llvm-objdump, llvm-readobj), python3 with unicorn (see requirements-test.txt).
set -eu
cd "$(dirname "$0")"
PY=${PYTHON:-python3}
./build.sh
$PY -m tests.inspect_tool build/success.macho build/guard_fault.macho > build/inspect.log
grep '^OK ' build/inspect.log
A04_REQUIRE_EMU=1 $PY -m unittest -v tests.test_fixtures
