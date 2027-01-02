#!/bin/sh
set -eu
cd "$(dirname "$0")"
export RUST_MIN_STACK=33554432
cargo fmt --check
cargo test --offline --locked
