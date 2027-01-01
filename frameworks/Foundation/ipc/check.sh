#!/bin/sh
# N08 Foundation/ipc check: build the engine with the test stubs, run every group,
# grade the positive transcript and the wire vectors, and prove the negative control
# fails on a mutant that skips reply class checks. Build products go to $OUT.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-$here/build}
CC=${CC:-$(command -v clang || command -v cc)}
mkdir -p "$OUT"
flags="-std=c11 -D_GNU_SOURCE -Wall -Wextra -Werror -Wno-unused-parameter -g -O1 -pthread -I$here/include -I$here/src -I$here/tests"
san=${SAN:--fsanitize=address,undefined -fno-omit-frame-pointer}
srcs="$here/src/tfi_base.c $here/src/tfi_process.c $here/src/tfi_coder.c $here/src/tfi_xpc.c $here/src/tfi_distnote.c"
stubs="$here/tests/stub_xpc.c $here/tests/stub_spawn.c $here/tests/stub_runloop.c $here/tests/test_main.c"

echo "== build ($CC)"
$CC $flags -o "$OUT/child" "$here/tests/child.c"
$CC $flags $san -o "$OUT/test_ipc" $srcs $stubs
$CC $flags -DTFI_MUTANT_NO_REPLY_CHECK -o "$OUT/test_ipc_mutant" $srcs $stubs

fail=0
run() { echo "== $1"; shift; if "$@"; then echo "pass"; else echo "FAIL"; fail=1; fi; }

run "groups" "$OUT/test_ipc" "$OUT/child" all
run "positive transcript" sh -c "'$OUT/test_ipc' '$OUT/child' positive > '$OUT/positive.txt' && diff -u '$here/tests/expected/positive.txt' '$OUT/positive.txt'"
run "wire vectors" sh -c "'$OUT/test_ipc' '$OUT/child' vectors > '$OUT/vectors.txt' && python3 '$here/tests/grade_vectors.py' '$here/tests/vectors.json' '$OUT/vectors.txt' '$OUT/test_ipc' '$OUT/child'"
run "negative transcript" sh -c "'$OUT/test_ipc' '$OUT/child' negative | grep reply: > '$OUT/negative.txt'; diff -u '$here/tests/expected/negative.txt' '$OUT/negative.txt'"
run "unsupported traps" sh -c "! '$OUT/test_ipc' '$OUT/child' unsupported 2> '$OUT/trap.txt' >/dev/null; grep -qx 'T0 UNSUPPORTED 0 ipc_task_pty' '$OUT/trap.txt'"
echo "== negative control on mutant (must FAIL)"
if "$OUT/test_ipc_mutant" "$OUT/child" negative > "$OUT/mutant.txt" 2>&1; then
    echo "FAIL: mutant without reply class checks passed the negative control"; fail=1
else
    grep FAIL "$OUT/mutant.txt" | head -3; echo "pass (mutant caught)"
fi
[ $fail = 0 ] && echo "N08 check: PASS" || { echo "N08 check: FAIL"; exit 1; }
