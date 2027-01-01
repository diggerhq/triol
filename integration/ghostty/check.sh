#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
for tool in plan start; do
    cargo build --quiet --locked --manifest-path "runtime/$tool/Cargo.toml" \
        --target-dir "runtime/$tool/target" --bin "t$tool"
done
exec python3 -I -B integration/ghostty/probe.py "$@"
