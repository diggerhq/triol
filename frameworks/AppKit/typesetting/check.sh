#!/bin/sh
# U04-2 check: builds the typesetting core with the stub metrics, runs the
# vectors and fuzz, then proves the negative controls fail named vectors.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # build <linebreak.c> <layout.c> <out>
    "${CC:-cc}" -std=c11 -Wall -Wextra -Werror -pedantic -I. -Itests ${CFLAGS:-} \
        "$1" text.c "$2" tests/stub_metrics.c tests/run.c -o "$3"
}
build linebreak.c layout.c "$tmp/run"
"$tmp/run" tests | tee "$tmp/out"
grep -qx 'RESULT PASS' "$tmp/out"

# mutant <name> <file> <sed expression> <expected failure line (fixed string)>
mutant() {
    sed "$3" "$2" > "$tmp/$1.c"
    if cmp -s "$2" "$tmp/$1.c"; then echo "mutant $1: pattern not found"; exit 1; fi
    if [ "$2" = linebreak.c ]; then build "$tmp/$1.c" layout.c "$tmp/$1"
    else build linebreak.c "$tmp/$1.c" "$tmp/$1"; fi
    status=0
    "$tmp/$1" tests > "$tmp/$1.out" || status=$?
    if [ "$status" = 0 ]; then echo "mutant $1: survived"; exit 1; fi
    grep -F "$4" "$tmp/$1.out" > /dev/null || { echo "mutant $1: wrong failure"; cat "$tmp/$1.out"; exit 1; }
    echo "negative $1: $(grep -F "$4" "$tmp/$1.out" | head -1)"
}
# Break inside a non-breaking pair: drop LB12 (GL x).
mutant no-lb12 linebreak.c '/LB12$/d' \
    'FAIL linebreak LB12-gl-id: before scalar 2 expected x got /'
# Stale fragments: later paragraphs keep their old anchors after an edit.
mutant stale-anchor layout.c 's/L->paras\[i\].start = (uint32_t)(L->paras\[i\].start + delta);//' \
    'FAIL layout edit-touches-one-paragraph after edit 1: incremental differs from full at paragraph 2'
# Stale fragments: the edited range's last paragraph is reused, not relaid.
mutant stale-merge layout.c 's/p1 = para_for(L, b);/p1 = p0 + 0 * b;/' \
    'FAIL layout edit-crlf-join after edit 2:'
echo "U04-2 typesetting: PASS"
