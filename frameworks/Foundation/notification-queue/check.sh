#!/bin/sh
# N03-2 host checks for the NSNotificationQueue core: unit checks and the 24
# vectors of tests/vectors.json under ASan/UBSan, a TSan run of the unit checks
# where the host supports it, and two fault builds that must fail named vectors:
#   TRNQ_FAULT_SENDER_AS_NAME  (coalesces on name when asked for sender only)
#   TRNQ_FAULT_IDLE_FIRST      (posts idle notifications before ASAP ones)
# The run loop is a stub (tests/stub_runloop.c). No network, SDK or Mac. Not a guest run.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CC=${CC:-cc}
CF="-std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g -Iinclude -Itests"
if echo 'int main(void){return 0;}' | $CC -x c -fsanitize=address,undefined -o "$out/probe" - 2>/dev/null && "$out/probe"; then
  CF="$CF -fsanitize=address,undefined -fno-sanitize-recover=undefined"
  echo "sanitizers: address,undefined"
else
  echo "sanitizers: none (compiler cannot build them)"
fi
SRC="src/trnq.c tests/stub_runloop.c"
$CC $CF -o "$out/test_unit" $SRC tests/test_unit.c -lpthread
$CC $CF -o "$out/nq_driver" $SRC tests/nq_driver.c -lpthread
$CC $CF -DTRNQ_FAULT_SENDER_AS_NAME -o "$out/nq_sender_as_name" $SRC tests/nq_driver.c -lpthread
$CC $CF -DTRNQ_FAULT_IDLE_FIRST -o "$out/nq_idle_first" $SRC tests/nq_driver.c -lpthread

"$out/test_unit"
echo "vectors sha256 $(sha256sum tests/vectors.json | cut -d' ' -f1)"
python3 -I tests/run_vectors.py "$out/nq_driver" tests/vectors.json

# TSan: cross-thread enqueue/dequeue against a draining loop.
if echo 'int main(void){return 0;}' | $CC -x c -fsanitize=thread -o "$out/tprobe" - 2>/dev/null && "$out/tprobe" 2>/dev/null; then
  $CC -std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g -fsanitize=thread -Iinclude -Itests \
    -o "$out/test_unit_tsan" $SRC tests/test_unit.c -lpthread
  TSAN_OPTIONS=halt_on_error=1 "$out/test_unit_tsan"
  echo "PASS tsan unit checks"
else
  echo "SKIP tsan (host cannot run ThreadSanitizer binaries)"
fi

# Negative controls: each fault build must fail exactly its named vectors.
neg() {
  bin=$1; shift
  if ! python3 -I tests/run_vectors.py "$out/$bin" tests/vectors.json "$@" > "$out/$bin.log"; then
    echo "FAIL negative control $bin: did not fail exactly the named vectors"; cat "$out/$bin.log"; exit 1
  fi
  grep '^FAIL' "$out/$bin.log" | sed "s/^/PASS negative control $bin caught: /"
}
neg nq_sender_as_name --expect-fail coalesce_on_sender_only --expect-fail coalesce_on_sender_nil_matches_nil --expect-fail dequeue_matching_sender
neg nq_idle_first --expect-fail asap_before_idle_same_checkpoint

# Target compile for the guest ABI when a cross clang with pthread headers exists.
if command -v clang >/dev/null 2>&1 && printf '#include <pthread.h>\n' | clang --target=arm64-apple-macos14 -x c -fsyntax-only - 2>/dev/null; then
  clang --target=arm64-apple-macos14 -std=c11 -Wall -Wextra -Werror -O2 -Iinclude -c src/trnq.c -o "$out/trnq.o"
  echo "PASS arm64-apple-macos14 compile of src/trnq.c"
else
  echo "SKIP arm64-apple-macos14 compile (no cross clang with Darwin pthread headers)"
fi
echo "N03-2 check: all passed"
