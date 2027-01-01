#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo fmt --check
cargo fmt --manifest-path qemu/Cargo.toml --check
python3 -I check.py
