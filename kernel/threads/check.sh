#!/bin/sh
# F03 check. Host: format, lint, unit tests, the schedule explorer against its
# recorded vector, the bare-metal library and harness builds, and b05/run.sh
# (F03 joined to B05 tasks: glue tests, glue mutants, second thread stacks).
#   --qemu     also boot the harness kernel: the pass transcript (wall-clock
#              timer x10 and icount x1) and three negative controls that must
#              be caught (GPR, FP/SIMD, TLS restore skipped/corrupted), and
#              qemu/planted.py: one planted bug per scenario. Then the b05
#              guest (MMU on, B05 task): a real second stack and guard mapped
#              and returned through B01, with two negatives (leaked frame on
#              unmap, overlapping stack mapping) that must be caught.
#   --mutants  also run mutants.py (scheduler mutants must all be killed).
# Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
T=aarch64-unknown-none-softfloat
QEMU_RUN=0 MUTANTS=0
for a in "$@"; do
    case $a in
        --qemu) QEMU_RUN=1 ;;
        --mutants) MUTANTS=1 ;;
        *) echo "usage: check.sh [--qemu] [--mutants]" >&2; exit 2 ;;
    esac
done

cargo fmt -- --check
cargo fmt --manifest-path qemu/Cargo.toml -- --check
cargo clippy --locked --all-targets --features std -- -D warnings
cargo test --locked --features std
cargo run --locked --quiet --features std --bin explore -- --bound 4 --expect vectors/f03-explore-v0.json
cargo build --locked --target $T
CARGO_TARGET_DIR=$CARGO_TARGET_DIR/b05 sh b05/run.sh
# The harness is its own workspace; keep its target dir inside qemu/.
(cd qemu && CARGO_TARGET_DIR=target cargo clippy --locked --target $T -- -D warnings)
for f in "" break-gpr break-fp break-tls; do
    (cd qemu && CARGO_TARGET_DIR=target/${f:-pass} cargo build --locked --target $T ${f:+--features $f})
done
# The b05 guest (F03 + B05 + B01 + A07 under QEMU) is its own workspace too.
cargo fmt --manifest-path b05/qemu/Cargo.toml -- --check
for f in "" leak-frame overlap-stack; do
    (cd b05/qemu && CARGO_TARGET_DIR=target cargo clippy --locked --target $T ${f:+--features $f} -- -D warnings)
    (cd b05/qemu && CARGO_TARGET_DIR=target/${f:-pass} cargo build --locked --target $T ${f:+--features $f})
done

if [ $QEMU_RUN = 1 ]; then
    elf() { echo "qemu/target/$1/$T/debug/tirol-threads-qemu"; }
    i=0
    while [ $i -lt 10 ]; do
        python3 -I qemu/run.py "$(elf pass)" --expect qemu/expect/pass.txt \
            --log /tmp/f03-pass-$i.log >/dev/null 2>/tmp/f03-pass.err || {
            cat /tmp/f03-pass.err >&2; exit 1; }
        i=$((i + 1))
    done
    python3 -I qemu/run.py "$(elf pass)" --icount --expect qemu/expect/pass.txt \
        --log /tmp/f03-pass-icount.log >/dev/null 2>/tmp/f03-pass.err || {
        cat /tmp/f03-pass.err >&2; exit 1; }
    echo "qemu pass transcript: 10/10 wall-clock timer, 1/1 icount"
    # Each negative must fail the preserve case with its class (see worker.S).
    for pair in break-gpr:100 break-fp:200 break-tls:300; do
        f=${pair%%:*} code=${pair#*:}
        if python3 -I qemu/run.py "$(elf $f)" --expect qemu/expect/pass.txt >/tmp/f03-$f.txt 2>/dev/null; then
            echo "negative $f: NOT caught" >&2; exit 1
        fi
        grep -q "^F03Q CASE preserve exit=$code " /tmp/f03-$f.txt || {
            echo "negative $f: wrong failure" >&2; cat /tmp/f03-$f.txt >&2; exit 1; }
        echo "negative $f: caught (preserve exit=$code)"
    done
    # One planted bug per scenario, each caught first in its own scenario.
    python3 -I qemu/planted.py
    # Second thread stack on a real B05 task, MMU on.
    g() { echo "b05/qemu/target/$1/$T/debug/tirol-threads-b05-qemu"; }
    python3 -I b05/qemu/run.py "$(g pass)" --expect b05/qemu/expect/pass.txt \
        --log /tmp/f03-b05-pass.log >/dev/null 2>/tmp/f03-b05.err || {
        cat /tmp/f03-b05.err >&2; exit 1; }
    echo "b05 guest: second stack, guard, overlap refused, stale fault; every frame returned"
    # Each negative must fail with its own signature.
    for pair in "leak-frame:^F03S TEARDOWN reaped=1 released=2 leaked_frames=1 " \
        "overlap-stack:^F03S SPAWN tid=0x[0-9a-f]* top=top frames=+0 "; do
        f=${pair%%:*} sig=${pair#*:}
        if python3 -I b05/qemu/run.py "$(g $f)" --expect b05/qemu/expect/pass.txt >/tmp/f03-b05-$f.txt 2>/dev/null; then
            echo "negative $f: NOT caught" >&2; exit 1
        fi
        grep -q "$sig" /tmp/f03-b05-$f.txt || {
            echo "negative $f: wrong failure" >&2; cat /tmp/f03-b05-$f.txt >&2; exit 1; }
        echo "negative $f: caught ($(grep -m1 "$sig" /tmp/f03-b05-$f.txt))"
    done
fi

if [ $MUTANTS = 1 ]; then
    python3 -I mutants.py
fi
echo "F03 check: pass"
