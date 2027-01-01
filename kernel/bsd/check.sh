#!/bin/sh
# B02 check: format, lint, host tests (incl. the A02 fact-sheet replay), the bare-metal
# build, and the serial transcript against the A08 runner's record grammar. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I - "$PWD/../../qa/runner" vectors/v0.txt <<'PY'
import re, sys
sys.path.insert(0, sys.argv[1])
import t0
n = 0
for line in open(sys.argv[2], "rb").read().decode("ascii").splitlines():
    f = line.split(" ")
    assert f[0] == "T0", line
    g = t0.GRAMMAR[f[1]]
    assert len(f) - 2 == len(g) and all(re.fullmatch(p, x) for p, x in zip(g, f[2:])), line
    if f[1] == "DATA":
        assert len(f[4]) // 2 <= t0.LIMITS["data_bytes"], line
    n += 1
print(f"v0.txt: {n} records match the A08 grammar")
PY
if [ "${1:-}" = --qemu ]; then
    unset CARGO_TARGET_DIR
    python3 -I kevent/check.py
fi
echo "B02 check: pass"
