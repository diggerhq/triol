#!/bin/sh
# U21 host check. Needs clang on Linux. Run from anywhere.
# U21_KEEP=<dir> keeps the scenario logs.
#   1. compile the freestanding core as an arm64 Mach-O object (no SDK)
#   2. build host test programs (stub CF, ports, router, fake app, helper)
#   3. run the scenario as separate processes and diff every log
#   4. negative controls: T0 UNSUPPORTED traps and three mutant builds
set -eu
cd "$(dirname "$0")"
here=$(pwd)
out=$(mktemp -d)
pids=""
cleanup() {
    for p in $pids; do kill "$p" 2>/dev/null || true; done
    rm -rf "$out"
}
trap cleanup EXIT INT TERM
CFLAGS="-std=c11 -Wall -Wextra -Werror -Qunused-arguments -Iinclude -Itests -I."
CORE="AX.c Events.c Wire.c"

for f in $CORE; do
    clang $CFLAGS -target arm64-apple-macos11 -ffreestanding -c "$f" \
        -o "$out/$(basename "$f" .c).o"
done
echo "ok arm64 Mach-O objects: $CORE"

# build <dir> <core sources...>
build() {
    d=$1
    shift
    mkdir -p "$d"
    for b in app helper evserver; do
        clang $CFLAGS "$@" tests/cf.c tests/ports.c "tests/$b.c" -o "$d/$b"
    done
    clang $CFLAGS tests/raw.c tests/ports.c -o "$d/raw"
}

wait_for() { # file pattern
    i=0
    while ! grep -q "$2" "$1" 2>/dev/null; do
        i=$((i + 1))
        [ $i -lt 100 ] || { echo "timeout waiting for '$2' in $1"; cat "$1"; exit 1; }
        sleep 0.1
    done
}

# scenario <bin dir> <run dir>: writes logs into the run dir
scenario() {
    bin=$1
    run=$2
    mkdir -p "$run"
    export TIROL_AX_DIR="$run"
    "$bin/evserver" >"$run/router.log" &
    r=$!
    pids="$pids $r"
    wait_for "$run/router.log" "router: ready"
    "$bin/app" >"$run/app.raw" &
    a=$!
    pids="$pids $a"
    wait_for "$run/app.raw" "app: ready"
    # trust is off by default: no settings file
    timeout 20 "$bin/helper" untrusted "$a" >"$run/untrusted.log" 2>&1 || true
    timeout 5 "$bin/raw" "$a" >"$run/raw.log" 2>&1 || true
    timeout 5 "$bin/raw" tap >>"$run/raw.log" 2>&1 || true
    # the guest setting turns trust on for the helper only
    echo helper >"$run/trusted"
    timeout 30 "$bin/helper" trusted "$a" >"$run/trusted.log" 2>&1 &
    h=$!
    wait_for "$run/trusted.log" "tap ready"
    "$bin/raw" inject 00   # X04 stub: hardware A, rewritten by the tap
    "$bin/raw" inject 01   # X04 stub: hardware S, seen and passed
    wait "$h" || true
    timeout 5 "$bin/raw" "$a" >>"$run/raw.log" 2>&1 || true
    # revoke: the setting is read on every call
    rm "$run/trusted"
    timeout 20 "$bin/helper" untrusted "$a" >"$run/revoked.log" 2>&1 || true
    sleep 0.2
    kill "$a" "$r"
    wait "$a" "$r" 2>/dev/null || true
    sed "s/^app: ready [0-9]*$/app: ready PID/" "$run/app.raw" >"$run/app.log"
}

build "$out/good" $CORE
scenario "$out/good" "$out/run"
if [ -n "${U21_KEEP:-}" ]; then mkdir -p "$U21_KEEP"; cp "$out"/run/*.log "$U21_KEEP"/; fi
for f in untrusted raw trusted revoked app router; do
    diff -u "tests/expected/$f.txt" "$out/run/$f.log"
done
echo "ok scenario: untrusted refused, trusted listed windows, AXPress, observer, tap rewrite"

# Negative: calls outside the implemented set trap with their symbol token.
for c in set:ax_setattributevalue forpid:cg_eventtapcreateforpid; do
    rc=0
    TIROL_AX_DIR="$out/run" "$out/good/helper" unsupported "${c%%:*}" \
        >"$out/unsup.out" 2>"$out/unsup.err" || rc=$?
    test "$rc" = 77
    grep -Fx "T0 UNSUPPORTED 0 ${c#*:}" "$out/unsup.err" >/dev/null
    if grep -q returned "$out/unsup.out"; then exit 1; fi
done
grep -ho 'HIPortUnsupported("[^"]*")' AX.c Events.c |
    sed 's/.*("\(.*\)")/\1/' | while read -r w; do
        echo "$w" | grep -Eqx '[0-9a-z_]{1,32}' || { echo "bad token $w"; exit 1; }
    done
echo "ok unsupported traps: ax_setattributevalue, cg_eventtapcreateforpid"

# Mutants: each must make the comparison above fail.
mutant() { # name sed-expression file expected-log-that-must-differ
    mkdir -p "$out/$1"
    cp $CORE "$out/$1/"
    sed "$2" "$3" >"$out/$1/$(basename "$3")"
    if cmp -s "$3" "$out/$1/$(basename "$3")"; then
        echo "mutant $1 did not apply"
        exit 1
    fi
    (cd "$out/$1" && cp -r "$here/include" "$here/tests" "$here/Ports.h" \
        "$here/Internal.h" . && build "$out/$1/bin" $CORE)
    scenario "$out/$1/bin" "$out/$1/run" >/dev/null 2>&1 || true
    if cmp -s "tests/expected/$4.txt" "$out/$1/run/$4.log"; then
        echo "mutant $1 not caught by $4.log"
        exit 1
    fi
    echo "ok mutant $1 caught by $4.log; first divergence:"
    diff "tests/expected/$4.txt" "$out/$1/run/$4.log" | grep '^[<>]' | head -2 | sed 's/^/     /'
}
# app side stops enforcing trust: the forged client gets the windows
mutant no_server_trust 's/if (HIPortTrusted(clients\[c\].pid) != 1) {/if (0) {/' AX.c raw
# the tap verdict is ignored: the app sees the original key
mutant ignore_tap_result 's/^        LineEvent(&l, d->type, d->key, d->flags);/        LineEvent(\&l, type, key, flags);/' Events.c app
# notifications are never delivered to observers
mutant no_notify 's/^        LineStart(&l, "E");/        continue;/' AX.c trusted
echo "PASS U21 host check"
