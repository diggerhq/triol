#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

build_run() {
    clang -Wall -Wextra -Werror -O2 "$@" vectors.m ../decode.c ../runtime.c -o "$out/probe"
    "$out/probe" >"$out/actual" 2>"$out/cli" || { cat "$out/cli" >&2; exit 1; }
    echo 'v=0|default|dev.tirol.l10|format|none|visible=orchid hidden=<private>' |
        diff -u - "$out/cli"
}

build_run
diff -u expected.tsv "$out/actual"
cat "$out/cli"
echo "PASS $(wc -l < expected.tsv) encoding vectors and CLI stderr"

build_run -DDROP_PRIVATE
if cmp -s expected.tsv "$out/actual"; then
    echo "private string mutant escaped" >&2
    exit 1
fi
# Require precisely the intended divergence, not an arbitrary failure.
sed '/^%{private}s[[:space:]]/s/03012108/03012008/' expected.tsv |
    diff -u - "$out/actual"
echo 'PASS caught %{private}s descriptor 0x21 -> 0x20 at byte 2'
