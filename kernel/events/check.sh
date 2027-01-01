#!/bin/sh
# F07 check for kernel/events. Host: format, lint, unit and vector tests, the
# 120-ordering race test, the bare-metal build, the independent Python model
# diffed against the Rust trace runner on every vector, and mutants.py (each
# planted hub bug must be caught: the negative controls).
#   --qemu   also build and boot the two-task guest harness (qemu/) and its
#            negative builds (qemu/check-qemu.sh).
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

cargo fmt -- --check
cargo clippy --locked --all-targets --features std -- -D warnings
cargo test --locked --features std
cargo build --locked --target $T

# Independent model (written from SEMANTICS.md only) vs the Rust runner.
cargo build --locked --quiet --features std --bin trace
TRACE="$CARGO_TARGET_DIR/debug/trace"
fail=0
for f in vectors/*.trace; do
    if ! python3 -I tools/model.py "$f" >/tmp/f07-model.out 2>&1; then
        echo "model failed on $f:" >&2; cat /tmp/f07-model.out >&2; fail=1; continue
    fi
    "$TRACE" "$f" >/tmp/f07-rust.out
    if ! diff -u /tmp/f07-model.out /tmp/f07-rust.out >/tmp/f07-diff.out; then
        echo "model and hub differ on $f:" >&2; cat /tmp/f07-diff.out >&2; fail=1
    fi
done
[ $fail = 0 ]
echo "model diff: $(ls vectors/*.trace | wc -l) traces identical"

python3 -I mutants.py

if [ $QEMU_RUN = 1 ]; then
    sh qemu/check-qemu.sh
fi
echo "F07 check: pass"
