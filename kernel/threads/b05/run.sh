#!/bin/sh
# F03 joined to B05 (kernel/tasks): fmt, clippy, the glue tests, the glue
# mutants (the QEMU guest in qemu/ runs from ../check.sh --qemu). Host only.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -I mutants.py
echo "F03 with B05: pass"
