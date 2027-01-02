#!/bin/sh
# Use only the supplied local CPU ICD and its compatible loader.
set -eu
test "$(git -C "$1" rev-parse HEAD)" = 8c473a111d30c193683b93600b6f571940800d08
loader=$(realpath "$2")
export VK_DRIVER_FILES="$(realpath "$3")"
test -f "$loader" && test -f "$VK_DRIVER_FILES"
mkdir "$4"
exe=$4/instance
"${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -I"$1/include" \
    "-DLOCAL_DRIVER=\"$loader\"" instance.c -ldl -o "$exe"
run() {
    expected=$1
    shift
    rc=0
    "${RUNNER:-env}" "$exe" "$@" || rc=$?
    echo "exit $rc expected $expected"
    test "$rc" = "$expected"
}
run 10 --missing-path
run 11 --missing-symbol
run 0
