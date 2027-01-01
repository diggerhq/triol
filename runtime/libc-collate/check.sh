#!/usr/bin/env bash
# L05-5-1 check: fetch pinned CLDR/UCD and the Darwin-carried collation code
# through I01, generate the C and en_US.UTF-8 LC_COLLATE files, grade
# strcoll/wcscoll/strxfrm through the original loader (tcoll) and a host build
# of Darwin's collate.c/strcoll.c/strxfrm.c/wcscoll.c against hand vectors and
# an independent UCA oracle, and run the negative controls. Everything is
# built under a temp directory; nothing generated is written to the repository.
#   L0551_WORK=dir   keep outputs there (default: a new mktemp dir, removed)
#   L0551_CACHE=dir  reuse downloads across runs (default: $L0551_WORK/cache)
set -u
here=$(cd "$(dirname "$0")" && pwd)
if [ -n "${L0551_WORK:-}" ]; then work=$L0551_WORK; mkdir -p "$work"
else work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; fi
cache=${L0551_CACHE:-$work/cache}
py() { python3 -I "$@"; }
cc=${CC:-cc}
fails=0
result() {  # name status detail
  echo "RESULT $1 $2${3:+ $3}"
  [ "$2" = pass ] || fails=$((fails + 1))
}
expect_fail() {  # name pattern cmd...: the command must fail and print pattern
  local name=$1 pat=$2; shift 2
  local out; out=$("$@" 2>&1); local rc=$?
  echo "$out" | sed 's/^/  /' | grep -v " pass$" | head -12
  if [ $rc -ne 0 ] && echo "$out" | grep -q -- "$pat"; then result "$name" pass "rejected: $pat"
  else result "$name" fail "rc=$rc, wanted $pat"; fi
}
run() {  # name cmd...: the command must succeed
  local name=$1; shift
  local out; out=$("$@" 2>&1); local rc=$?
  echo "$out" | sed 's/^/  /' | tail -${TAIL:-6}
  if [ $rc -eq 0 ]; then result "$name" pass; else result "$name" fail "rc=$rc"; fi
}

echo "== build the original loader"
t=$work/tcoll
if $cc -std=c11 -D_POSIX_C_SOURCE=200809L -O2 -Wall -Wextra -Werror -o "$t" \
     "$here/src/tcoll.c" "$here/src/tcollate.c"; then result tcoll-build pass
else result tcoll-build fail; echo "SUMMARY fail"; exit 1; fi

echo "== fetch pinned inputs through I01 ($cache)"
dests=$(py "$here/fetch.py" "$cache") || { result fetch fail; echo "SUMMARY fail"; exit 1; }
cldr=$(echo "$dests" | grep '/cldr-46-uca$')
ucd=$(echo "$dests" | grep '/ucd-16.0.0$')
dl=$(echo "$dests" | grep '/darling-libc-collate$')
result fetch pass "$cldr $ucd $dl"

echo "== build the Darwin-carried FreeBSD collation code for the host"
h=$work/darwin-harness
if $cc -std=gnu11 -O1 -Werror=implicit-function-declaration -Werror=int-conversion -D__APPLE__ -D__LIBC__ '-D__FBSDID(x)=' -I"$here/host/shim" \
     -I"$dl/locale/FreeBSD" -o "$h" "$here/host/darwin_harness.c" "$dl/locale/FreeBSD/collate.c" \
     "$dl/string/FreeBSD/wcscoll.c" "$dl/string/FreeBSD/strcoll.c" "$dl/string/FreeBSD/strxfrm.c"
then result harness-build pass
else result harness-build fail; echo "SUMMARY fail"; exit 1; fi

echo "== unit tests (synthetic table, named rejections)"
TAIL=20 run unit env TCOLL="$t" DARWIN="$h" python3 -I "$here/test_collate.py"

echo "== generate"
g=$work/gen
run generate py "$here/collate_gen.py" --cldr "$cldr" --ucd "$ucd" --out "$g"
en=$g/en_US.UTF-8/LC_COLLATE
py "$here/collate_gen.py" --cldr "$cldr" --ucd "$ucd" --out "$work/gen2" >/dev/null
run generate-reproducible cmp "$en" "$work/gen2/en_US.UTF-8/LC_COLLATE"
(cd "$g" && sha256sum C/LC_COLLATE en_US.UTF-8/LC_COLLATE | sed 's/^/  output /')
run loads-tcoll-en_US "$t" "$en" utf8 </dev/null
run loads-tcoll-C "$t" "$g/C/LC_COLLATE" bytes </dev/null
run loads-darwin-en_US "$h" "$g" en_US.UTF-8 </dev/null

O="$here/uca_oracle.py"
echo "== hand vectors: strcoll, wcscoll and strxfrm"
run vectors-C-builtin py "$O" vectors "$cldr" "$ucd" "$here/vectors/c.json" "$t" --builtin-c
run vectors-C-file py "$O" vectors "$cldr" "$ucd" "$here/vectors/c.json" "$t" "$g/C/LC_COLLATE" bytes
run vectors-C-darwin py "$O" vectors "$cldr" "$ucd" "$here/vectors/c.json" "$h" "$g" C
run vectors-en_US-tcoll py "$O" vectors "$cldr" "$ucd" "$here/vectors/en_US.json" "$t" "$en" utf8
run vectors-en_US-darwin py "$O" vectors "$cldr" "$ucd" "$here/vectors/en_US.json" "$h" "$g" en_US.UTF-8

echo "== CLDR 46 CollationTest (NON_IGNORABLE) against the UCA oracle"
TAIL=9 run conformance-tcoll py "$O" conformance "$cldr" "$ucd" --dump "$work/conf.tcoll" "$t" "$en" utf8
TAIL=9 run conformance-darwin py "$O" conformance "$cldr" "$ucd" --dump "$work/conf.darwin" "$h" "$g" en_US.UTF-8
run tcoll-eq-darwin cmp "$work/conf.tcoll" "$work/conf.darwin"

echo "== known divergence: empty string vs an all-ignorable string"
for r in tcoll darwin; do
  if [ $r = tcoll ]; then a=$(printf 'c - e2808b\nx -\nx e2808b\n' | "$t" "$en" utf8 | tail -3 | tr '\n' ' ')
  else a=$(printf 'c - e2808b\nx -\nx e2808b\n' | "$h" "$g" en_US.UTF-8 | tail -3 | tr '\n' ' '); fi
  echo "RESULT empty-vs-ignorable-$r diverges \"\" vs U+200B: $a(UCA: equal; wcscoll orders the empty string first, strxfrm keys are both empty)"
done

echo "== negative controls"
mkdir -p "$work/swap/en_US.UTF-8" "$work/swapC" "$work/trunc/en_US.UTF-8" "$work/magic/en_US.UTF-8"
py "$here/mutate.py" "$en" "$work/swap/en_US.UTF-8/LC_COLLATE" swap 0x61,0x62
py "$here/mutate.py" "$g/C/LC_COLLATE" "$work/swapC/LC_COLLATE" swap 0x61,0x62
py "$here/mutate.py" "$en" "$work/trunc/en_US.UTF-8/LC_COLLATE" truncate
py "$here/mutate.py" "$en" "$work/magic/en_US.UTF-8/LC_COLLATE" magic
SW=latin-lowercase,case,words,prefix,expansion-ligature
run neg-swap-en_US-tcoll py "$O" vectors "$cldr" "$ucd" "$here/vectors/en_US.json" --expect-fail $SW "$t" "$work/swap/en_US.UTF-8/LC_COLLATE" utf8
run neg-swap-en_US-darwin py "$O" vectors "$cldr" "$ucd" "$here/vectors/en_US.json" --expect-fail $SW "$h" "$work/swap" en_US.UTF-8
run neg-swap-C-tcoll py "$O" vectors "$cldr" "$ucd" "$here/vectors/c.json" --expect-fail latin-lowercase,case,prefix "$t" "$work/swapC/LC_COLLATE" bytes
expect_fail neg-swap-unnamed "FAIL en_US.UTF-8" py "$O" vectors "$cldr" "$ucd" "$here/vectors/en_US.json" "$t" "$work/swap/en_US.UTF-8/LC_COLLATE" utf8
expect_fail neg-truncate-tcoll "REJECT SIZE_MISMATCH" "$t" "$work/trunc/en_US.UTF-8/LC_COLLATE" utf8
expect_fail neg-truncate-darwin "REJECT EINVAL" "$h" "$work/trunc" en_US.UTF-8
expect_fail neg-magic-tcoll "REJECT BAD_MAGIC" "$t" "$work/magic/en_US.UTF-8/LC_COLLATE" utf8
expect_fail neg-magic-darwin "REJECT EFTYPE" "$h" "$work/magic" en_US.UTF-8

if [ $fails -eq 0 ]; then echo "SUMMARY pass"; else echo "SUMMARY fail ($fails)"; exit 1; fi
