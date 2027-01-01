#!/bin/sh
# K04 QEMU guest check (adapted from kernel/events/qemu/check-qemu.sh, F07):
# builds the harness and its negative control, runs the pass build 5 times
# (+ once under -icount), and expects the negative control to fail with its
# exact line while every other case still passes. Exit 0 only if all hold.
set -u
cd "$(dirname "$0")" || exit 1
T=aarch64-unknown-none-softfloat
ELF=debug/tirol-kevent-ext-qemu
CASES=6
fails=0
summary=""
# QEMU's own complaint (for example a missing ROM), if it printed one.
why() { grep -m1 '^qemu-system' "$1"; }
note() { summary="$summary
$1"; [ "${1#FAIL}" = "$1" ] || fails=$((fails + 1)); }

cargo fmt --check >/dev/null 2>&1 && note "ok   cargo fmt --check" || note "FAIL cargo fmt --check"
cargo clippy --locked --offline --target $T -- -D warnings >/dev/null 2>&1 \
    && note "ok   cargo clippy -D warnings" || note "FAIL cargo clippy -D warnings"

for v in pass drop-machport-wake; do
    feat=""; [ $v = pass ] || feat="--features $v"
    # shellcheck disable=SC2086
    if CARGO_TARGET_DIR=target/$v cargo build --locked --offline --target $T $feat >/dev/null 2>&1; then
        note "ok   build $v"
    else
        note "FAIL build $v"
    fi
done

for i in 1 2 3 4 5; do
    if python3 -I run.py target/pass/$T/$ELF --expect expect/pass.txt --timeout 30 \
        >/dev/null 2>target/run-pass-$i.err; then
        note "ok   pass run $i: $(grep RESULT target/run-pass-$i.err)"
    else
        note "FAIL pass run $i: $(grep RESULT target/run-pass-$i.err) $(why target/run-pass-$i.err)"
    fi
done
if python3 -I run.py target/pass/$T/$ELF --expect expect/pass.txt --icount --timeout 60 \
    >/dev/null 2>target/run-icount.err; then
    note "ok   pass run -icount shift=4: $(grep RESULT target/run-icount.err)"
else
    note "FAIL pass run -icount shift=4: $(grep RESULT target/run-icount.err) $(why target/run-icount.err)"
fi

neg() { # feature, exact expected FAIL line
    out=target/run-$1.out
    python3 -I run.py target/$1/$T/$ELF --expect expect/pass.txt --timeout 60 >"$out" 2>"$out.err"
    rc=$?
    passed=$(grep -c '^K04Q CASE [a-z_]* PASS$' "$out")
    if [ $rc -ne 0 ] && grep -qxF "$2" "$out" && grep -qx "K04Q FAIL" "$out" \
        && [ "$passed" -eq $((CASES - 1)) ]; then
        note "ok   $1 fails as planted: $2 (other cases PASS: $passed)"
    else
        note "FAIL $1 did not fail with '$2' alone (rc=$rc, other PASS=$passed) $(why "$out.err")"
    fi
}
neg drop-machport-wake "K04Q CASE mach_source FAIL timeout"

echo "K04 QEMU check summary:$summary"
if [ $fails -eq 0 ]; then echo "check-qemu: OK"; else echo "check-qemu: $fails FAILED"; fi
[ $fails -eq 0 ]
