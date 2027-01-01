#!/bin/sh
# K11-3 check. Host: format, lint, the router tests, the negative-control test
# build (break-exit-wake), and the bare-metal library build.
#   --qemu   also build and boot the EL0 guest (qemu/): the pass transcript and
#            the break-exit-wake negative control, judged by qa/runner/t0.py.
# F06 and K11 are unmerged: run this through tools/with-deps.sh, which supplies
# them at the pinned commits.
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
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --features break-exit-wake -- -D warnings
cargo test --locked
# Negative control: with the exit wake dropped, the blocked wait4 is never woken
# and F03 reports Deadlock (the test's cfg(feature) branch asserts exactly that).
cargo test --locked --features break-exit-wake --test router wait4_blocks_and_child_exit_wakes_it
cargo build --locked --target $T

if [ $QEMU_RUN = 1 ]; then
    sh qemu/run.sh
fi
echo "K11-3 check: ok"
