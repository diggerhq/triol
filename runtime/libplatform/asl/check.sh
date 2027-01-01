#!/bin/sh
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export LC_ALL=C
python3 -I prepare.py "$tmp"
build() {
  clang -std=c11 -Wall -Wextra -Werror -O2 -I. "$tmp/simple.c" host.c -o "$tmp/test"
}
check_delivery() {
  "$tmp/test" delivery >"$tmp/out" 2>"$tmp/err" || return 1
  test ! -s "$tmp/out" || return 1
  if ! grep -Fxq 'level 3 %f' "$tmp/err"; then
    echo 'FAIL asl_level_err_stderr'
    return 1
  fi
  diff -u stderr.txt "$tmp/err"
}
build
check_delivery
echo 'PASS asl_level_err_stderr and full CLI transcript'
"$tmp/test"
clang -target arm64-apple-macos11 -O2 -ffreestanding -fno-builtin -fno-stack-protector \
  -ffixed-x18 -Wall -Wextra -Werror -Wno-unused-command-line-argument -I. \
  -c "$tmp/simple.c" -o "$tmp/simple.o"
llvm-nm -u "$tmp/simple.o" | sort >"$tmp/imports"
printf '%s\n' ___mmap ___munmap ___write_nocancel | diff -u - "$tmp/imports"
echo 'PASS Mach-O imports'
sed 's/return level >= 0/return level != 3 \&\& level >= 0/' delivery.h >"$tmp/delivery.h"
build
if check_delivery >"$tmp/result"; then echo 'mutant survived'; exit 1; fi
grep -Fx 'FAIL asl_level_err_stderr' "$tmp/result" >/dev/null
sed '/^level 3 %f$/d; /^cli: failure$/d; /\[Level 3\]$/d' stderr.txt | diff -u - "$tmp/err"
echo 'PASS drop-ERR mutant rejected by asl_level_err_stderr'
