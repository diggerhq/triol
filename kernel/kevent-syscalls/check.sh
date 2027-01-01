#!/bin/sh
# K04-1 check. Host: fmt, clippy, tests, and each negative-control feature
# must fail exactly its named host test. `--qemu` also runs qemu/check-qemu.sh
# (six K04 EL0 cases through the router, 5 runs + -icount, three negatives).
# Needs kernel/kevent-ext (K04, #200) in the tree: this branch pins worker/K04.
set -u
cd "$(dirname "$0")" || exit 1
fails=0
step() { if "$@" >/dev/null 2>&1; then echo "ok   $*"; else echo "FAIL $*"; fails=$((fails + 1)); fi; }
[ -f ../kevent-ext/Cargo.toml ] || { echo "FAIL kernel/kevent-ext (K04 #200) missing"; exit 1; }
step cargo fmt --check
step cargo clippy --all-targets -- -D warnings
step cargo test
negh() { # feature, the one host test it must break
    out=$(cargo test --features "$1" 2>&1)
    nf=$(printf '%s\n' "$out" | grep -c '^test .* FAILED$')
    if printf '%s\n' "$out" | grep -qx "test $2 ... FAILED" && [ "$nf" -eq 1 ]; then
        echo "ok   host negative $1 fails only $2"
    else
        echo "FAIL host negative $1 (failed tests: $nf, want only $2)"; fails=$((fails + 1))
    fi
}
negh neg-374-as-369 kevent_qos_uses_the_qos_layout_and_flags_in_x7
negh neg-stale-resume kevent64_blocks_and_resume_rereads_the_eventlist
if [ "${1:-}" = --qemu ]; then
    (cd qemu && ./check-qemu.sh) || fails=$((fails + 1))
fi
if [ $fails -eq 0 ]; then echo "check: OK"; else echo "check: $fails FAILED"; fi
[ $fails -eq 0 ]
