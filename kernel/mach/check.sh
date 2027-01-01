#!/bin/sh
# F04 check: format, lint, host tests (model, random walks, trap-layer round trip pinned
# in vectors/v0.json) and the bare-metal build. Run from anywhere.
# Slower, separate: python3 mutants.py (planted bugs the tests must catch).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); assert d["v"]==0 and d["steps"]; print("v0.json:", len(d["steps"]), "steps")' vectors/v0.json
# Pre-integration with B05 (kernel/tasks, PR #33): real launched tasks carry the messages.
if [ -f ../tasks/Cargo.toml ]; then
    (cd b05 && cargo fmt -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked)
    echo "B05 integration: pass"
else
    echo "B05 integration: NOT RUN (kernel/tasks absent)"
fi
echo "F04 check: pass"
