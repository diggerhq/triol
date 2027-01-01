#!/bin/sh
# K04 check for kernel/kevent-ext. Host: format, lint, unit/scenario/vector
# tests, the bare-metal build, the independent Python model diffed against the
# Rust trace runner on every vector, the brief's negative control (one dropped
# EVFILT_MACHPORT wakeup must make the mach-source scenario time out), and
# mutants.py (each planted engine bug must be caught).
#   --qemu   also build and boot the guest harness (qemu/check-qemu.sh).
# Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
T=aarch64-unknown-none-softfloat
QEMU_RUN=0
for a in "$@"; do
    case $a in
        --qemu) QEMU_RUN=1 ;;
        *) echo "usage: check.sh [--qemu]" >&2; exit 2 ;;
    esac
done
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

cargo fmt -- --check
cargo clippy --locked --all-targets --features std -- -D warnings
cargo test --locked --features std
cargo build --locked --target $T

# Independent model (written from SEMANTICS.md only) vs the Rust runner.
cargo build --locked --quiet --features std --bin trace
TRACE="$CARGO_TARGET_DIR/debug/trace"
fail=0
for f in vectors/*.trace; do
    if ! python3 -I tools/model.py "$f" >"$TMP/model.out" 2>&1; then
        echo "model failed on $f:" >&2; cat "$TMP/model.out" >&2; fail=1; continue
    fi
    "$TRACE" "$f" >"$TMP/rust.out"
    if ! diff -u "$TMP/model.out" "$TMP/rust.out" >"$TMP/diff.out"; then
        echo "model and engine differ on $f:" >&2; cat "$TMP/diff.out" >&2; fail=1
    fi
done
[ $fail = 0 ]
echo "model diff: $(ls vectors/*.trace | wc -l) traces identical"

# Negative control: drop one EVFILT_MACHPORT wakeup; the mach-source scenario
# must time out (and only the mach scenarios may fail).
if cargo test --locked --features std,drop-machport-wake --test dispatch \
        >"$TMP/neg.out" 2>&1; then
    echo "negative control: dispatch tests PASSED with a dropped wakeup" >&2; exit 1
fi
grep -q "mach source timed out: the EVFILT_MACHPORT wakeup was lost" "$TMP/neg.out" || {
    echo "negative control failed for the wrong reason:" >&2; cat "$TMP/neg.out" >&2; exit 1; }
failed=$(grep -E '^    [a-z0-9_]+$' "$TMP/neg.out" | sort | tr -d ' ' | tr '\n' ' ')
[ "$failed" = "mach_recv_source_direct_receive mach_source_wakes_a_blocked_kevent64 " ] || {
    echo "negative control: unexpected failures: $failed" >&2; exit 1; }
echo "negative control: dropped EVFILT_MACHPORT wakeup -> mach source timed out"

python3 -I mutants.py

if [ $QEMU_RUN = 1 ]; then
    sh qemu/check-qemu.sh
fi
echo "K04 check: pass"
