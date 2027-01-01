#!/bin/sh
# K04-1 QEMU guest check (K04's check-qemu.sh, itself from F07): builds the
# harness whose Darwin calls go through tirol-kevent-syscalls, runs it 5
# times (+ once under -icount) against K04's unchanged transcript, and
# expects each negative control to fail with exactly its listed case lines
# while every other case still passes. Exit 0 only if all hold.
set -u
cd "$(dirname "$0")" || exit 1
T=aarch64-unknown-none-softfloat
ELF=debug/tirol-kevent-syscalls-qemu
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

for v in pass drop-machport-wake neg-374-as-369 neg-stale-resume; do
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

neg() { # feature, then every expected FAIL line (exact); the rest must PASS
    v=$1; shift
    out=target/run-$v.out
    python3 -I run.py target/$v/$T/$ELF --expect expect/pass.txt --timeout 60 >"$out" 2>"$out.err"
    rc=$?
    passed=$(grep -c '^K04Q CASE [a-z_]* PASS$' "$out")
    failed=$(grep -c '^K04Q CASE [a-z_]* FAIL' "$out")
    ok=1
    for l in "$@"; do grep -qxF "$l" "$out" || ok=0; done
    if [ $rc -ne 0 ] && [ $ok -eq 1 ] && grep -qx "K04Q FAIL" "$out" \
        && [ "$failed" -eq $# ] && [ "$passed" -eq $((CASES - $#)) ]; then
        note "ok   $v fails as planted: $(printf '%s; ' "$@")(other cases PASS: $passed)"
    else
        note "FAIL $v did not fail with exactly: $(printf '%s; ' "$@")(rc=$rc, PASS=$passed, FAIL=$failed) $(why "$out.err")"
    fi
}
# K04's engine-side control, still caught through the router.
neg drop-machport-wake "K04Q CASE mach_source FAIL timeout"
# K04-1: 374 decoded with the kevent64 (369) layout.
neg neg-374-as-369 "K04Q CASE dispatch_after FAIL exit=1" "K04Q CASE read_source FAIL exit=2" \
    "K04Q CASE user FAIL timeout" "K04Q CASE unsupported FAIL exit=11"
# K04-1: resume reports the call done without re-reading the event list.
neg neg-stale-resume "K04Q CASE mach_source FAIL exit=12" "K04Q CASE user FAIL exit=80"

echo "K04-1 QEMU check summary:$summary"
if [ $fails -eq 0 ]; then echo "check-qemu: OK"; else echo "check-qemu: $fails FAILED"; fi
[ $fails -eq 0 ]
