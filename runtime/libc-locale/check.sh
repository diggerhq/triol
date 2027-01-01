#!/usr/bin/env bash
# L05-5 check: fetch pinned inputs through I01, generate the C and en_US.UTF-8
# locale files, compare them with the UCD and POSIX oracles through the
# original reader and a host build of the Darwin-carried FreeBSD rune loader,
# and run the negative controls. Everything is built under a temp directory;
# nothing generated is written into the repository.
#   L055_WORK=dir   keep outputs there (default: a new mktemp dir, removed)
#   L055_CACHE=dir  reuse downloads across runs (default: $L055_WORK/cache)
set -u
here=$(cd "$(dirname "$0")" && pwd)
if [ -n "${L055_WORK:-}" ]; then work=$L055_WORK; mkdir -p "$work"
else work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; fi
cache=${L055_CACHE:-$work/cache}
py() { python3 -I "$@"; }
fails=0
result() {  # name status detail
  echo "RESULT $1 $2${3:+ $3}"
  [ "$2" = pass ] || fails=$((fails + 1))
}
expect_fail() {  # name pattern cmd...: the command must fail and print pattern
  local name=$1 pat=$2; shift 2
  local out; out=$("$@" 2>&1); local rc=$?
  echo "$out" | sed 's/^/  /' | head -5
  if [ $rc -ne 0 ] && echo "$out" | grep -q -- "$pat"; then result "$name" pass "rejected: $pat"
  else result "$name" fail "rc=$rc, wanted $pat"; fi
}
run() {  # name cmd...: the command must succeed
  local name=$1; shift
  local out; out=$("$@" 2>&1); local rc=$?
  echo "$out" | sed 's/^/  /' | tail -5
  if [ $rc -eq 0 ]; then result "$name" pass; else result "$name" fail "rc=$rc"; fi
}

echo "== unit tests"
run unit py "$here/test_locale.py"

echo "== fetch pinned inputs through I01 ($cache)"
dests=$(py "$here/fetch.py" "$cache") || { result fetch fail; echo "SUMMARY fail"; exit 1; }
ucd=$(echo "$dests" | grep '/ucd-16.0.0$')
libc=$(echo "$dests" | grep '/darling-libc-rune$')/locale/FreeBSD
result fetch pass "$ucd $libc"

echo "== generate"
run generate-A py "$here/locale_gen.py" --ucd "$ucd" --out "$work/A"
run generate-B py "$here/locale_gen.py" --ucd "$ucd" --out "$work/B" --format B
run reader-validates py "$here/locale_read.py" "$work"/A/*/LC_* "$work/B/en_US.UTF-8/LC_CTYPE"

echo "== build the Darwin-carried FreeBSD rune loader for the host"
h=$work/harness
if cc -std=gnu11 -O1 -w -D__APPLE__ '-D__FBSDID(x)=' -I"$here/host/shim" -I"$libc" \
     -o "$h" "$here/host/harness.c" "$libc/rune.c" "$libc/runetype.c" \
     "$libc/tolower.c" "$libc/toupper.c"; then result harness-build pass
else result harness-build fail; echo "SUMMARY fail"; exit 1; fi

echo "== every code point 0..0x10FFFF against pinned UCD 16.0.0"
u=$work/A/en_US.UTF-8/LC_CTYPE
run dump-reader py "$here/locale_read.py" --dump "$u" "$work/reader.dump"
run dump-loader "$h" "$u" "$work/loader.dump"
run dump-loader-B "$h" "$work/B/en_US.UTF-8/LC_CTYPE" "$work/loaderB.dump"
run ucd-reader py "$here/ucd_oracle.py" utf8 "$ucd" "$work/reader.dump" --name reader
run ucd-loader py "$here/ucd_oracle.py" utf8 "$ucd" "$work/loader.dump" --name loader
run ucd-loader-B py "$here/ucd_oracle.py" utf8 "$ucd" "$work/loaderB.dump" --name loader-B
run reader-eq-loader cmp "$work/reader.dump" "$work/loader.dump"

echo "== C locale against POSIX"
c=$work/A/C/LC_CTYPE
run dump-reader-C py "$here/locale_read.py" --dump "$c" "$work/readerC.dump"
run dump-loader-C "$h" "$c" "$work/loaderC.dump"
run posix-reader-C py "$here/ucd_oracle.py" c "$work/readerC.dump" --name reader-C
run posix-loader-C py "$here/ucd_oracle.py" c "$work/loaderC.dump" --name loader-C
run posix-text-C py "$here/ucd_oracle.py" text "$work/A/C" "$here/vectors/text.json" C
run text-en_US py "$here/ucd_oracle.py" text "$work/A/en_US.UTF-8" "$here/vectors/text.json" en_US.UTF-8

echo "== negative controls"
for k in magic overlap; do
  mkdir -p "$work/bad-$k"; py "$here/mutate.py" "$u" "$work/bad-$k/LC_CTYPE" $k
done
expect_fail neg-magic-reader BAD_MAGIC py "$here/locale_read.py" "$work/bad-magic/LC_CTYPE"
expect_fail neg-magic-loader "REJECT .* EFTYPE" "$h" "$work/bad-magic/LC_CTYPE" "$work/x.dump"
expect_fail neg-overlap-reader OVERLAPPING_RANGES py "$here/locale_read.py" "$work/bad-overlap/LC_CTYPE"
expect_fail neg-overlap-walk HARNESS_OVERLAPPING_RANGES "$h" --walk "$work/bad-overlap/LC_CTYPE"
# Known divergence, reported not hidden: Darwin's loader does not check range order.
if "$h" "$work/bad-overlap/LC_CTYPE" "$work/x.dump" >/dev/null 2>&1; then
  echo "RESULT neg-overlap-loader diverges loader accepts overlapping ranges (no check in rune.c)"
else result neg-overlap-loader pass "loader rejected"; fi
for cp in U+00B5 U+0130; do
  d=$work/drop-$cp
  py "$here/locale_gen.py" --ucd "$ucd" --out "$d" --drop-case $cp >/dev/null
  "$h" "$d/en_US.UTF-8/LC_CTYPE" "$d/loader.dump" >/dev/null
  py "$here/locale_read.py" --dump "$d/en_US.UTF-8/LC_CTYPE" "$d/reader.dump"
  expect_fail neg-drop-$cp-loader "MISMATCH loader $cp: .*!= UCD" py "$here/ucd_oracle.py" utf8 "$ucd" "$d/loader.dump" --name loader
  expect_fail neg-drop-$cp-reader "MISMATCH reader $cp: .*!= UCD" py "$here/ucd_oracle.py" utf8 "$ucd" "$d/reader.dump" --name reader
  if py "$here/ucd_oracle.py" utf8 "$ucd" "$d/reader.dump" --name reader | grep -q "FAIL reader: 1 code points"; then
    result neg-drop-$cp-only pass "exactly one code point differs"
  else result neg-drop-$cp-only fail; fi
done

if [ $fails -eq 0 ]; then echo "SUMMARY pass"; else echo "SUMMARY fail ($fails)"; exit 1; fi
