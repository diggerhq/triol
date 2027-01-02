#!/bin/sh
# N03 host checks: unit checks under ASan/UBSan, the mixed trace 50 times graded
# against the hand-derived reference, and two negative controls that must FAIL:
# a build whose timers ignore modes (a default-mode timer fires during a
# tracking-mode run) and a reference with two events swapped.
# No network, SDK or Mac. Not a guest run.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CC=${CC:-cc}
RUNS=${N03_RUNS:-50}
CF="-std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g -Iinclude -Isrc"
if echo 'int main(void){return 0;}' | $CC -x c -fsanitize=address,undefined -o "$out/probe" - 2>/dev/null; then
  CF="$CF -fsanitize=address,undefined -fno-sanitize-recover=undefined"
fi
SRC="src/rl_runloop.c src/rl_thread.c src/rl_opqueue.c src/rl_notify.c tests/stub_core.c tests/stub_dispatch.c"
$CC $CF -o "$out/test_main" $SRC tests/test_main.c -lpthread
$CC $CF -o "$out/rl_trace" $SRC tests/rl_trace.c -lpthread
$CC $CF -DTRL_FAULT_IGNORE_MODES -o "$out/rl_trace_fault" $SRC tests/rl_trace.c -lpthread

"$out/test_main"

echo "expected sha256 $(sha256sum tests/expected/rl_trace.txt | cut -d' ' -f1)"
i=1
while [ "$i" -le "$RUNS" ]; do
  "$out/rl_trace" > "$out/trace.$i"
  i=$((i + 1))
done
python3 -I tests/grade.py tests/expected/rl_trace.txt "$out"/trace.*

# negative control 1: timers ignore modes
"$out/rl_trace_fault" > "$out/fault.txt"
if python3 -I tests/grade.py tests/expected/rl_trace.txt "$out/fault.txt" > "$out/fault.grade"; then
  echo "FAIL negative control: mode-ignoring build was accepted"; exit 1
fi
grep -q "timerD fired in tracking mode, scheduled for default" "$out/fault.grade" || {
  echo "FAIL negative control: grader did not name the default-mode timer in tracking"; cat "$out/fault.grade"; exit 1; }
echo "PASS negative control: $(grep -o 'timerD fired in tracking mode, scheduled for default' "$out/fault.grade")"

# negative control 2: a reference with two events swapped is rejected
awk 'NR==7{a=$0; next} NR==8{print; print a; next} {print}' tests/expected/rl_trace.txt > "$out/swapped.txt"
if python3 -I tests/grade.py "$out/swapped.txt" "$out/trace.1" > "$out/swap.grade"; then
  echo "FAIL negative control: swapped reference accepted"; exit 1
fi
echo "PASS negative control: swapped reference rejected ($(grep -o 'first divergence at line [0-9]*' "$out/swap.grade"))"

# Target compile for the guest ABI when a cross clang with pthread headers exists.
if command -v clang >/dev/null 2>&1 && printf '#include <pthread.h>\n' | clang --target=arm64-apple-macos14 -x c -fsyntax-only - 2>/dev/null; then
  for f in src/*.c; do
    clang --target=arm64-apple-macos14 -std=c11 -Wall -Wextra -Werror -O2 -Iinclude -Isrc -c "$f" -o "$out/$(basename "$f").o"
  done
  echo "PASS arm64-apple-macos14 compile of src/*.c"
else
  echo "SKIP arm64-apple-macos14 compile (no cross clang with Darwin pthread headers)"
fi
echo "N03 check: all passed"
