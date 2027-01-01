#!/bin/sh
# L02-3 check: format and lint the shim kernel and the K02 repro, run the repro, then build
# the kernel, boot it in QEMU and grade every L02 case against L02's harness (tools/run.py).
# Needs rustup 1.90.0 (rustfmt, clippy, aarch64-unknown-none-softfloat), python3, git,
# clang + ld64.lld (LLVM 21, for L02's fixtures) and qemu-system-aarch64.
# Exit status is tools/run.py's: non-zero while K02's 32-entry map cap blocks the positives.
set -eu
cd "$(dirname "$0")"
OUT="${1:-$PWD/out}"
cargo fmt --manifest-path kernel/Cargo.toml -- --check
cargo fmt --manifest-path repro/Cargo.toml -- --check
cargo clippy --locked --manifest-path repro/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path repro/Cargo.toml
exec python3 -I tools/run.py --out "$OUT"
