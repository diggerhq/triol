#!/bin/sh
# U19 ServiceManagement: fmt, clippy, host tests, vector replay, aarch64 no_std build, planted bugs.
set -eu
cd "$(dirname "$0")"
cargo fmt --check
if cargo clippy --version >/dev/null 2>&1; then
    cargo clippy -q --all-targets -- -D warnings
else
    echo "clippy not installed: skipped"
fi
cargo test -q
cargo build -q --lib --target aarch64-unknown-none-softfloat
python3 tools/mutants.py
