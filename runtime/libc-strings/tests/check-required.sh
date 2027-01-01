#!/bin/sh
# Run the actual positive gate with a wrong strtonum result in a temporary copy.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R check.sh src tools tests vectors "$tmp/"
cat >"$tmp/src/shim_none.c" <<'C'
#include <errno.h>
#include "tgt.h"
static long long (*real_num)(const char *, long long, long long, const char **);
static long long wrong_errno(const char *s, long long lo, long long hi, const char **err) {
    long long value = real_num(s, lo, hi, err);
    if (*err) errno = EDOM;
    return value;
}
void tgt_shim(struct tgt *t) {
    real_num = t->strtonum;
    if (real_num) t->strtonum = wrong_errno;
}
C
rc=0
"$tmp/check.sh" "$tmp/out" >"$tmp/log" 2>&1 || rc=$?
test "$rc" = 1
grep -F 'FAIL glibc+libbsd: runner exit 1, expected 0' "$tmp/log"
grep -F 'FAIL strtonum.errno.too_large via libbsd (libbsd required)' "$tmp/log"
grep -F 'L05-4 check: FAILED' "$tmp/log"
