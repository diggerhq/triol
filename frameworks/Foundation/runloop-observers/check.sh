#!/bin/sh
# N03-1 host checks. Builds N03's engine as pinned at worker/N03 6bf3b23
# (engine/n03, unchanged) with engine/hooks.patch applied in a temp dir, plus
# src/trlo.c, with clang -fblocks, libBlocksRuntime and ASan/UBSan. Then:
#   1. N03's own unit checks and 50 graded N03 traces on the patched engine;
#   2. this module's unit checks;
#   3. the N03-1 trace 50 times, graded against tests/expected/trace.txt, with
#      the perform-block wake latency under the bound;
#   4. negative controls that must FAIL at a named line: beforeWaiting fired
#      after the wait (line 13), and blocks run whatever their modes, so the
#      tracking-mode block K4 runs in the default-mode run (line 6).
# No network, SDK or Mac. Not a guest run.
set -eu
cd "$(dirname "$0")"
here=$(pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CC=${CC:-clang}
RUNS=${N03_1_RUNS:-50}
BOUND_MS=${N03_1_WAKE_BOUND_MS:-50}
export N03_1_WAKE_BOUND_MS="$BOUND_MS"

cp -R engine/n03 "$out/n03"
(cd "$out/n03" && patch -s -p1 < "$here/engine/hooks.patch")
E="$out/n03"
CF="-std=gnu11 -fblocks -Wall -Wextra -Werror -O1 -g -I$E/include -I$E/src -Iinclude"
CF="$CF -fsanitize=address,undefined -fno-sanitize-recover=undefined -fno-omit-frame-pointer"
LIBS="-lBlocksRuntime -lpthread"
ENG="$E/src/rl_runloop.c $E/src/rl_thread.c $E/src/rl_opqueue.c $E/src/rl_notify.c src/trlo.c"
STUBS="$E/tests/stub_core.c $E/tests/stub_dispatch.c"

$CC $CF -o "$out/n03_test_main" $ENG $STUBS "$E/tests/test_main.c" $LIBS
$CC $CF -o "$out/n03_trace" $ENG $STUBS "$E/tests/rl_trace.c" $LIBS
$CC $CF -o "$out/unit" $ENG tests/unit.c $LIBS
$CC $CF -o "$out/trace" $ENG tests/trace.c $LIBS
$CC $CF -DTRLO_FAULT_BW_AFTER_WAIT -o "$out/trace_fault_bw" $ENG tests/trace.c $LIBS
$CC $CF -DTRLO_FAULT_BLOCKS_IGNORE_MODES -o "$out/trace_fault_modes" $ENG tests/trace.c $LIBS
# The module alone also builds as plain C11 without blocks.
cc_plain=${CC_PLAIN:-$CC}
$cc_plain -std=c11 -Wall -Wextra -Werror -O2 -I$E/include -Iinclude -fno-blocks -c src/trlo.c -o "$out/trlo_noblocks.o" 2>/dev/null \
  || $cc_plain -std=c11 -Wall -Wextra -Werror -O2 -I$E/include -Iinclude -c src/trlo.c -o "$out/trlo_noblocks.o"
echo "PASS src/trlo.c builds as C11 without blocks"

echo "== N03 checks on the patched engine"
"$out/n03_test_main"
i=1
# N03's trace is timing-bound (U = 10 ms) and diverges now and then under ASan
# on the pristine engine too (host: 8/200 pristine vs 9/200 patched at scale 1;
# at scale 4, 1 in 150). Run it at scale 4 and rerun a diverging run once; the
# rerun count is printed. Two divergences in a row fail. Override: N03_SCALE.
N03_SCALE=${N03_SCALE:-4}; export N03_SCALE
G="$E/tests/grade.py"; X="$E/tests/expected/rl_trace.txt"
reruns=0
while [ "$i" -le "$RUNS" ]; do
    "$out/n03_trace" > "$out/n03_trace.$i"
    if ! python3 -I "$G" "$X" "$out/n03_trace.$i" > "$out/n03_grade" 2>&1; then
        echo "rerun: $(grep FAIL "$out/n03_grade" | head -1)"
        reruns=$((reruns + 1))
        "$out/n03_trace" > "$out/n03_trace.$i"
    fi
    i=$((i + 1))
done
python3 -I "$G" "$X" "$out"/n03_trace.*
echo "N03 trace reruns: $reruns"

echo "== N03-1 unit checks"
"$out/unit"

echo "== N03-1 trace x$RUNS (wake bound ${BOUND_MS} ms)"
echo "expected sha256 $(sha256sum tests/expected/trace.txt | cut -d' ' -f1)"
i=1
while [ "$i" -le "$RUNS" ]; do
  "$out/trace" > "$out/trace.$i" 2> "$out/trace_err.$i"
  i=$((i + 1))
done
python3 -I tests/grade.py tests/expected/trace.txt "$out"/trace.[0-9]*
cat "$out"/trace_err.* | awk '/^wake_latency_us/ {n++; s+=$2; if ($2>m) m=$2} END {
  if (n == 0) { print "FAIL no wake latency recorded"; exit 1 }
  printf "wake latency over %d runs: max %d us, mean %d us\n", n, m, s/n }'

expect_fail() { # name binary line
  "$out/$2" > "$out/$1.txt" 2> "$out/$1.err" || true
  if python3 -I tests/grade.py tests/expected/trace.txt "$out/$1.txt" > "$out/$1.grade"; then
    echo "FAIL negative control $1: accepted"; exit 1
  fi
  if ! grep -q "first divergence at line $3:" "$out/$1.grade"; then
    echo "FAIL negative control $1: not caught at line $3"; cat "$out/$1.grade"; exit 1
  fi
  echo "PASS negative control $1: $(grep -o "first divergence at line $3: got '[^']*'" "$out/$1.grade")"
}
echo "== negative controls"
expect_fail beforeWaiting_after_wait trace_fault_bw 13
expect_fail blocks_ignore_modes trace_fault_modes 6
grep -q "K4 ran in default mode, added for tracking" "$out/blocks_ignore_modes.grade" || {
  echo "FAIL negative control blocks_ignore_modes: mode check did not name K4"; exit 1; }
echo "PASS negative control blocks_ignore_modes: mode check names K4 in default mode"
echo "N03-1 check: all passed"
