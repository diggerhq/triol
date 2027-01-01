#!/bin/sh
set -eu
cd "$(dirname "$0")"
here=$PWD
umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
vector() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$here/tests/vectors.json" "$1"
}
clang -target arm64-apple-macos11 -c guest.S -o "$tmp/guest.o"
python3 tests/traps.py "$tmp/guest.o"
cc -std=c11 -Wall -Wextra -Werror -O2 trust.c items.c tests/test.c \
    $(pkg-config --cflags --libs libcrypto) -o "$tmp/test"
if [ "${1:-}" = --online ]; then
    python3 imports.py "$tmp/import"
    python3 roots.py "$tmp/import/third_party/s02-nss/certdata.txt" > "$tmp/roots.pem"
    test "$(grep -c 'BEGIN CERTIFICATE' "$tmp/roots.pem")" = "$(vector root_count)"
    echo "PASS $(vector root_count) unrestricted TLS anchors"
    printf bad > "$tmp/changed.txt"
    if python3 roots.py "$tmp/changed.txt" 2>"$tmp/error"; then exit 1; fi
    grep -qx "unexpected NSS snapshot" "$tmp/error"
fi
cd "$tmp"
mkdir db
openssl req -new -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
    -subj /CN=S02-root -addext basicConstraints=critical,CA:TRUE \
    -days "$(vector ca_days)" -keyout ca.key -out ca.pem
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
    -subj /CN=s02.invalid -keyout leaf.key -out leaf.csr
printf '%s\n' basicConstraints=CA:FALSE extendedKeyUsage=serverAuth > ext
openssl x509 -req -in leaf.csr -CA ca.pem -CAkey ca.key -set_serial 2 \
    -days "$(vector leaf_days)" -extfile ext -outform DER -out leaf.der
./test "$(vector expired_offset_seconds)" "$(vector expired_status)"
