#!/bin/sh
# F03 check. Host: format, lint, unit tests, the schedule explorer against its
# recorded vector, the bare-metal library and harness builds.
#   --qemu     also boot the harness kernel: the pass transcript (wall-clock
#              timer x10 and icount x1) and three negative controls that must
#              be caught (GPR, FP/SIMD, TLS restore skipped/corrupted), and
#              qemu/planted.py: one planted bug per scenario.
#   --mutants  also run mutants.py (scheduler mutants must all be killed).
#   --b05[=REF] also run b05/run.sh: glue tests and mutants against B05's
#              kernel/tasks at REF (default: the pinned worker/B05 commit).
# Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
T=aarch64-unknown-none-softfloat
QEMU_RUN=0 MUTANTS=0 B05=
for a in "$@"; do
    case $a in
        --qemu) QEMU_RUN=1 ;;
        --mutants) MUTANTS=1 ;;
        --b05) B05=pin ;;
        --b05=*) B05=${a#--b05=} ;;
        *) echo "usage: check.sh [--qemu] [--mutants] [--b05[=REF]]" >&2; exit 2 ;;
    esac
done

cargo fmt -- --check
cargo fmt --manifest-path qemu/Cargo.toml -- --check
cargo clippy --locked --all-targets --features std -- -D warnings
cargo test --locked --features std
cargo run --locked --quiet --features std --bin explore -- --bound 4 --expect vectors/f03-explore-v0.json
cargo build --locked --target $T
# The harness is its own workspace; keep its target dir inside qemu/.
(cd qemu && CARGO_TARGET_DIR=target cargo clippy --locked --target $T -- -D warnings)
for f in "" break-gpr break-fp break-tls; do
    (cd qemu && CARGO_TARGET_DIR=target/${f:-pass} cargo build --locked --target $T ${f:+--features $f})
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
fi

if [ $MUTANTS = 1 ]; then
    python3 -I mutants.py
fi
if [ -n "$B05" ]; then
    if [ "$B05" = pin ]; then sh b05/run.sh; else sh b05/run.sh "$B05"; fi
fi
echo "F03 check: pass"
