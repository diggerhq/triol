#!/bin/sh
# L02-1 gate: format, unit tests, no_std target build, corpus cross-check against llvm-objdump.
# Needs cargo, clang, ld64.lld, llvm-objdump (LLVM 19) and python3. Build products stay in target/.
set -eu
cd "$(dirname "$0")"
cargo fmt --check
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked --lib --target aarch64-unknown-none-softfloat -q
  echo "PASS no_std lib builds for aarch64-unknown-none-softfloat"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed"; exit 1
fi
cargo build --locked -q --example dump
out=target/corpus
rm -rf "$out"
sh fixtures/build.sh "$out"
python3 -I tools/corpus.py "$out"
python3 -I check.py "$out" target/debug/examples/dump "$@"
