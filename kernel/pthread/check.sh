#!/usr/bin/env bash
# K01 check: fmt, clippy, per-call host tests, the seeded host model over 100
# seeds (positive), the drop-waiter kernel (negative: must report timeout),
# and a bare-metal build of the kernel-side crate.
# Usage: kernel/pthread/check.sh   (from anywhere; needs rustup 1.90.0 with
# clippy, rustfmt and the aarch64-unknown-none-softfloat target)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
F="--offline --locked"
SEEDS=100
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }

echo "== fmt"
cargo fmt -- --check

echo "== clippy (host model, negative control, bare metal)"
cargo clippy $F --features std --all-targets --target-dir build/host -- -D warnings
cargo clippy $F --features std,drop-waiter --all-targets --target-dir build/neg -- -D warnings
cargo clippy $F --target $T --target-dir build/metal -- -D warnings

echo "== host tests"
cargo test $F --features std --target-dir build/host

echo "== bare-metal build (no_std, no model)"
cargo build $F --target $T --target-dir build/metal

echo "== positive: model, $SEEDS seeds per scenario, output must equal the vector"
cargo build $F --release --features std --bin model --target-dir build/host
for s in pthread8 workq; do
    want=$(python3 -c "import json;print(json.load(open('vectors/k01-v0.json'))['scenarios']['$s']['sha256'])")
    got=$(sha256sum "vectors/$s.expected" | cut -d' ' -f1)
    [ "$want" = "$got" ] || fail "vectors/$s.expected hash $got, vector says $want"
    out=$(build/host/release/model "$s" --seeds $SEEDS --expect "vectors/$s.expected") \
        || { echo "$out"; fail "positive $s"; }
    echo "$out" | head -1
    [ "$(echo "$out" | tail -1)" = "RESULT pass" ] || fail "positive $s did not pass"
done

echo "== negative: ulock_wake drops its waiter; the runner must say timeout"
cargo build $F --release --features std,drop-waiter --bin model --target-dir build/neg
set +e
out=$(build/neg/release/model pthread8 --seeds $SEEDS --expect vectors/pthread8.expected)
rc=$?
set -e
echo "$out" | grep -E '^(Pthread8|first|RESULT)'
[ $rc -eq 2 ] || fail "drop-waiter exit $rc, want 2 (timeout)"
[ "$(echo "$out" | tail -1)" = "RESULT timeout" ] || fail "drop-waiter not reported as timeout"
echo "$out" | grep -q 'timeout=0' && fail "drop-waiter never hung"
echo "negative drop-waiter: reported timeout (exit 2), not pass"

echo "CHECK PASS"
