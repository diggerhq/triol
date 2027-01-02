#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cc=${CLANG:-clang}
set -- -Wall -Wextra -Werror -Wno-unused-command-line-argument -Itests
"$cc" "$@" -target arm64-apple-macos11 -ffreestanding -c Tables.m -o "$out/Tables.o"
"$cc" "$@" -fobjc-runtime=gcc Tables.m tests/doubles.m tests/table.m \
    "${OBJC_LIB:--lobjc}" -lm -o "$out/table"
args=$(python3 -c 'import json
v=json.load(open("tests/vector.json"))
assert v["v"] == 0
print(*(int(v[k]) for k in ("rows","height","viewport","editRow","expectedId")))')
# Intentional word splitting of the five validated integers.
set -- $args
"$out/table" "$@" positive
negative() {
    mode=$1 code=$2 expected=$3
    shift 3
    status=0
    "$out/table" "$@" "$mode" >"$out/log" 2>&1 || status=$?
    cat "$out/log"
    test "$status" = "$code"
    grep -Fxq "$expected" "$out/log"
}
negative mutant 2 'data mismatch row=0 expected=9999 actual=9998' "$@"
negative invalid 77 'host unsupported u05_edit' "$@"
