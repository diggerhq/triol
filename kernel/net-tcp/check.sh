#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
./prepare.sh
export RUST_MIN_STACK=8388608
rustc -V
python3 --version
qemu-system-aarch64 --version | head -1
sha256sum tests/link.rs guest.py vector.json
cargo fmt --check
cargo test --release --locked --offline -- --nocapture
python3 mutants.py
python3 guest.py
