#!/bin/sh
# L05: grade a built Darwin libc with the L05-2 oracle (runtime/libc-abi).
#   grade.sh ABI_DIR OUT INCLUDE_DIR... -- DYLIB...
# Compiles the L05-2 probe against INCLUDE_DIRs (the build's SDK headers),
# grades layouts and link names, and grades exports against the union of
# DYLIBs (libsystem_c plus the siblings that own stat/select/syslog).
# Negative control: the same headers with st_uid/st_gid swapped in
# sys/stat.h must fail exactly on those fields.
set -eu
ABI=$1; OUT=$2; shift 2
INC=""
while [ "$1" != "--" ]; do INC="$INC -isystem $1"; STAT_DIRS="${STAT_DIRS:-} $1"; shift; done
shift
CLANG=${CLANG:-clang}
RES=$("$CLANG" -print-resource-dir)/include
mkdir -p "$OUT"
: > "$OUT/exports.txt"
for d in "$@"; do
  llvm-nm -gU "$d" | awk '{print $NF}' >> "$OUT/exports.txt"
  printf '%s %s\n' "$(sha256sum < "$d" | cut -c1-64)" "$(basename "$d")" >> "$OUT/dylibs.sha256"
done
sort -u -o "$OUT/exports.txt" "$OUT/exports.txt"

probe() { # label extra-include
  "$CLANG" --target=arm64-apple-macos11 -w -nostdinc -isystem "$RES" $2 $INC \
    -S -emit-llvm -O0 -o "$OUT/$1.ll" "$ABI/probe/probe.c"
  python3 -I "$ABI/tools/extract.py" ir "$OUT/$1.ll" --label "$1" > "$OUT/$1.json"
  set +e
  python3 -I "$ABI/tools/check.py" "$OUT/$1.json" --exports "$OUT/exports.txt" > "$OUT/$1.check.txt"
  echo $? > "$OUT/$1.rc"
  set -e
}

probe darling-libc ""
echo "positive: rc=$(cat "$OUT/darling-libc.rc")"; tail -1 "$OUT/darling-libc.check.txt"
grep '^FAIL' "$OUT/darling-libc.check.txt" || true

# Negative control: shadow sys/stat.h with st_uid and st_gid swapped.
src=""
for d in $STAT_DIRS; do [ -f "$d/sys/stat.h" ] && { src="$d/sys/stat.h"; break; }; done
mkdir -p "$OUT/neg/sys"
awk '/^[[:space:]]*uid_t[[:space:]]+st_uid;/ { held = $0; next }
     held != "" && /^[[:space:]]*gid_t[[:space:]]+st_gid;/ { print; print held; held = ""; next }
     { print }' "$src" > "$OUT/neg/sys/stat.h"
cmp -s "$src" "$OUT/neg/sys/stat.h" && { echo "negative: swap did not apply"; exit 1; }
probe swapped-stat "-isystem $OUT/neg"
echo "negative: rc=$(cat "$OUT/swapped-stat.rc")"
grep '^FAIL stat' "$OUT/swapped-stat.check.txt" || true
