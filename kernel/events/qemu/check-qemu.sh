#!/bin/sh
# F07 QEMU guest check: builds the harness and its three negative controls,
# runs the pass build 5 times (+ once under -icount), and expects each
# negative control to fail with its specific line. Exit 0 only if all hold.
set -u
cd "$(dirname "$0")" || exit 1
T=aarch64-unknown-none-softfloat
ELF=debug/tirol-events-qemu
fails=0
summary=""
# QEMU's own complaint (for example a missing ROM), if it printed one.
why() { grep -m1 '^qemu-system' "$1"; }
note() { summary="$summary
$1"; [ "${1#FAIL}" = "$1" ] || fails=$((fails + 1)); }

cargo fmt --check >/dev/null 2>&1 && note "ok   cargo fmt --check" || note "FAIL cargo fmt --check"
cargo clippy --locked --target $T -- -D warnings >/dev/null 2>&1 \
    && note "ok   cargo clippy -D warnings" || note "FAIL cargo clippy -D warnings"

for v in pass break-wake break-close break-idle; do
    feat=""; [ $v = pass ] || feat="--features $v"
    # shellcheck disable=SC2086
    if CARGO_TARGET_DIR=target/$v cargo build --locked --target $T $feat >/dev/null 2>&1; then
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

neg() { # feature, expected FAIL line prefix
    out=target/run-$1.out
    python3 -I run.py target/$1/$T/$ELF --expect expect/pass.txt --timeout 60 >"$out" 2>"$out.err"
    rc=$?
    line=$(grep -m1 -F "$2" "$out")
    if [ $rc -ne 0 ] && [ -n "$line" ] && grep -qx "F07Q FAIL" "$out"; then
        note "ok   $1 fails as planted: $line"
    else
        note "FAIL $1 did not fail with '$2' (rc=$rc) $(why "$out.err")"
    fi
}
neg break-wake "F07Q CASE pingpong FAIL deadlock"
neg break-close "F07Q CASE reuse FAIL stale="
neg break-idle "F07Q CASE timeout FAIL busy_loop"

echo "F07 QEMU check summary:$summary"
if [ $fails -eq 0 ]; then echo "check-qemu: OK"; else echo "check-qemu: $fails FAILED"; fi
[ $fails -eq 0 ]
