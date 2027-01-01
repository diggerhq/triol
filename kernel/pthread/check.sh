#!/usr/bin/env bash
# K01 check: fmt, clippy, per-call host tests, the seeded host model over 100
# seeds (positive), the drop-waiter kernel (negative: must report timeout),
# a bare-metal build of the kernel-side crate, and the QEMU guest: the EL0
# 8-thread program over 100 seeds (positive) and with drop-waiter (negative:
# must hang and be reported as timeout).
# Usage: kernel/pthread/check.sh   (from anywhere; needs rustup 1.90.0 with
# clippy, rustfmt and the aarch64-unknown-none-softfloat target, python3 and
# qemu-system-aarch64)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
F="--offline --locked"
SEEDS=100
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }

python3 qemu/test_runner.py

echo "== fmt"
cargo fmt -- --check
cargo fmt --manifest-path qemu/Cargo.toml -- --check

echo "== clippy (host model, negative control, bare metal)"
cargo clippy $F --features std --all-targets --target-dir build/host -- -D warnings
cargo clippy $F --features std,drop-waiter --all-targets --target-dir build/neg -- -D warnings
cargo clippy $F --target $T --target-dir build/metal -- -D warnings
cargo clippy $F --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu -- -D warnings
cargo clippy $F --manifest-path qemu/Cargo.toml --features drop-waiter --target $T --target-dir build/qemu-neg -- -D warnings

echo "== host tests"
cargo test $F --features std --target-dir build/host

echo "== bare-metal build (no_std, no model)"
cargo build $F --target $T --target-dir build/metal

echo "== positive: model, $SEEDS seeds per scenario, output must equal the vector"
cargo build $F --release --features std --bin model --target-dir build/host
for s in pthread8 workq timed cancel; do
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

echo "== QEMU guest: EL0 program, raw Darwin calls, $SEEDS seeds in one boot"
mkdir -p build/logs
cargo build $F --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
python3 qemu/run.py build/qemu/$T/debug/tirol-pthread-qemu --seeds $SEEDS \
    --expect vectors/pthread8.expected --log build/logs/qemu-pthread8.txt \
    || fail "qemu positive"

echo "== QEMU negative: drop-waiter guest must hang; the runner must say timeout"
cargo build $F --manifest-path qemu/Cargo.toml --features drop-waiter --target $T --target-dir build/qemu-neg
set +e
out=$(python3 qemu/run.py build/qemu-neg/$T/debug/tirol-pthread-qemu --seeds $SEEDS \
    --expect vectors/pthread8.expected --log build/logs/qemu-neg-drop-waiter.txt --expect-drop --timeout 15)
rc=$?
set -e
echo "$out"
[ $rc -eq 2 ] || fail "qemu drop-waiter exit $rc, want 2 (timeout)"
[ "$(echo "$out" | tail -1)" = "RESULT timeout" ] || fail "qemu drop-waiter not reported as timeout"
echo "negative qemu drop-waiter: reported timeout (exit 2), not pass"

# Exercise both new faults in the host model and the real EL0 probe.
for mutant in never-expire ignore-markcancel; do
    scenario=timed
    code=2
    reason='timeout deadline did not fire'
    opts=(--expect-overdue)
    if [ "$mutant" = ignore-markcancel ]; then
        scenario=cancel
        code=1
        reason='cancel: blocked waiter did not return EINTR'
        opts=()
    fi
    cargo build $F --release --features "std,$mutant" --bin model --target-dir build/neg
    rc=0
    out=$(build/neg/release/model "$scenario" --seeds "$SEEDS") || rc=$?
    echo "$out"
    [ "$rc" = "$code" ] && grep -Fq "$reason" <<<"$out" || fail "model $mutant"

    cargo build $F --manifest-path qemu/Cargo.toml --features "$mutant" --target "$T" --target-dir build/qemu-neg
    log=build/logs/qemu-$mutant.txt
    rc=0
    python3 qemu/run.py build/qemu-neg/$T/debug/tirol-pthread-qemu --seeds "$SEEDS" \
        --expect vectors/pthread8.expected --log "$log" "${opts[@]}" --timeout 5 || rc=$?
    [ "$rc" = "$code" ] || fail "guest $mutant"
    if [ "$scenario" = cancel ]; then
        grep -Fxq 'PTHQ s=0 FAIL cancel expected EINTR' "$log" || fail "guest cancel reason"
    fi
done
echo "CHECK PASS"
