#!/bin/sh
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    "${CC:-cc}" -std=c11 -Wall -Wextra -Werror -pedantic -I. ${CFLAGS:-} \
        "$1" layout.c tests/editor.c -o "$tmp/test"
}
build text.c
"$tmp/test" > "$tmp/out"
diff -u tests/expected.txt "$tmp/out"
cat "$tmp/out"
sed 's/void tx_break_typing(TxView \*v) { v->typing = false; }/void tx_break_typing(TxView *v) { (void)v; }/' text.c > "$tmp/merged.c"
build "$tmp/merged.c"
status=0
"$tmp/test" > "$tmp/negative" || status=$?
test "$status" = 42
grep -Fx 'merged runs: expected ab after first undo, got empty' "$tmp/negative"
