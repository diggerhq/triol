#!/bin/sh
# N05 host checks: build with warnings as errors (and ASan/UBSan when the compiler has
# them), run the unit checks, then grade tc_tool against tests/vectors.json and against
# Python's plistlib/json as independent implementations. No network, no SDK, no Mac.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CC=${CC:-cc}
CF="-std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g -Iinclude"
if echo 'int main(void){return 0;}' | $CC -x c -fsanitize=address,undefined -o "$out/probe" - 2>/dev/null; then
  CF="$CF -fsanitize=address,undefined -fno-sanitize-recover=undefined"
fi
$CC $CF -o "$out/test_main" src/*.c tests/stub_graph.c tests/test_main.c -lm
$CC $CF -o "$out/tc_tool" src/*.c tests/stub_graph.c tests/tc_tool.c -lm
"$out/test_main"
python3 -I tests/oracle.py "$out/tc_tool" tests/vectors.json "${N05_SEED:-5}" "${N05_COUNT:-300}"
# Target compile for the guest ABI when a cross clang is present (not a guest run).
if command -v clang >/dev/null 2>&1 && clang --target=arm64-apple-macos14 -x c -c -o /dev/null /dev/null 2>/dev/null; then
  for f in src/*.c; do
    clang --target=arm64-apple-macos14 -std=c11 -Wall -Wextra -Werror -O2 -Iinclude -c "$f" -o "$out/$(basename "$f").o"
  done
  echo "PASS arm64-apple-macos14 compile of src/*.c"
else
  echo "SKIP arm64-apple-macos14 compile (no cross clang)"
fi
echo "N05 check: all passed"
