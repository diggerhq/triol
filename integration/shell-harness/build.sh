#!/bin/sh
# Build main's B06 default kernel in a caller-owned scratch directory.
set -eu
cd "$(dirname "$0")/../.."
export TIROL_PAYLOADS="${1:?absolute scratch directory}/payloads"
OUT="$TIROL_PAYLOADS" sh integration/raw/payloads/build.sh
cargo build --offline --locked --manifest-path integration/raw/kernel/Cargo.toml \
    --target aarch64-unknown-none-softfloat --target-dir "$1/target"
