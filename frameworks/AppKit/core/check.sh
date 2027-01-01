#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
build() {
    clang -Wall -Wextra -Werror -Itests -I. Core.m tests/root.m "tests/$1.m" -l:libobjc.so.4 -o "$out/$1"
}
build chain
"$out/chain"
rc=0
"$out/chain" cycle 2>"$out/error" || rc=$?
test "$rc" = 77
grep -Fx 'T0 UNSUPPORTED 0 responder_cycle' "$out/error"
