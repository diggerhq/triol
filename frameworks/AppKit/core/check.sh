#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
build() {
    clang -Wall -Wextra -Werror -Itests -I. "${2:-Core.m}" tests/root.m tests/ports.m "tests/$1.m" -l:libobjc.so.4 -o "$out/$1"
}
clang -target arm64-apple-macos11 -Qunused-arguments -ffreestanding -Wall -Wextra -Werror -Itests -c Core.m -o "$out/Core.o"
build chain
"$out/chain"
rc=0
"$out/chain" cycle 2>"$out/error" || rc=$?
test "$rc" = 77
grep -Fx 'T0 UNSUPPORTED 0 responder_cycle' "$out/error"
build replay
rc=0
printf "0 99 0 0\n" | "$out/replay" >/dev/null 2>"$out/error" || rc=$?
test "$rc" = 77
grep -Fx "T0 UNSUPPORTED 0 appkit_event" "$out/error"
"$out/replay" <tests/input.tsv >"$out/actual"
diff -u tests/expected.txt "$out/actual"
# Reverse only the window search. Exercise real dispatch and require the
# first overlap to reach the rear tile, with the same initial framebuffer.
sed 's/windows\[i-1\] frame/windows[count-i] frame/; s/w = windows\[i-1\];/w = windows[count-i];/' Core.m >"$out/behind.m"
build replay "$out/behind.m"
"$out/replay" <tests/input.tsv >"$out/wrong"
head -8 "$out/actual" >"$out/image"
head -8 "$out/wrong" | diff - "$out/image"
test "$(sed -n '9p' "$out/wrong")" = 'A mouse 5 3'
if cmp -s tests/expected.txt "$out/wrong"; then exit 1; fi
echo "PASS host replay; rejected rear-window click"
