#!/bin/sh
# N07 host check. From the repo root: frameworks/CFNetwork/check.sh [--online]
# Needs cc, clang, pkg-config, libcurl (OpenSSL flavour, HTTP2), libssl,
# openssl CLI, python3 and nghttpd. Loopback only; --online also fetches the
# pinned curl and nghttp2 sources through I01.
set -eu
cd "$(dirname "$0")"
here=$PWD
umask 077
tmp=$(mktemp -d)
pids=
cleanup() {
    for p in $pids; do kill "$p" 2>/dev/null || :; done
    rm -rf "$tmp"
}
trap cleanup EXIT INT TERM

echo "== toolchain"
curl-config --version
curl-config --features | grep -qx HTTP2 || { echo "FAIL libcurl without HTTP2"; exit 1; }
curl-config --ssl-backends 2>/dev/null | grep -q OpenSSL || { echo "FAIL libcurl not on OpenSSL"; exit 1; }
openssl version
command -v nghttpd >/dev/null || { echo "FAIL nghttpd missing"; exit 1; }

echo "== guest traps"
clang -target arm64-apple-macos11 -c guest/guest.S -o "$tmp/guest.o"
python3 tests/traps.py "$tmp/guest.o" guest/guest.S

echo "== build"
build() { # out-dir src-dir
    cc -std=c11 -D_GNU_SOURCE -Wall -Wextra -Werror -O2 -I include -I "$2/src" -I tests \
        "$2"/src/*.c tests/unit.c $(pkg-config --cflags --libs libcurl libssl libcrypto) \
        -o "$1/unit"
    cc -std=c11 -D_GNU_SOURCE -Wall -Wextra -Werror -O2 -I include -I "$2/src" -I tests \
        "$2"/src/*.c tests/fetch.c tests/trust_stub.c tests/runloop.c \
        $(pkg-config --cflags --libs libcurl libssl libcrypto) -o "$1/fetch"
}
build "$tmp" .

echo "== unit"
"$tmp/unit"

echo "== fixtures"
pki="$tmp/pki"
mkdir "$pki" "$tmp/dl" "$tmp/h2root"
key() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$1" 2>/dev/null; }
key "$pki/ca.key"
openssl req -new -x509 -key "$pki/ca.key" -subj /CN=N07-test-root -days 2 \
    -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign \
    -out "$pki/ca.pem"
leaf() { # name san issuer(ca|self)
    key "$pki/$1.key"
    openssl req -new -key "$pki/$1.key" -subj "/CN=$1" -out "$pki/$1.csr"
    printf 'basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName=%s\n' "$2" > "$pki/$1.ext"
    if [ "$3" = ca ]; then
        openssl x509 -req -in "$pki/$1.csr" -CA "$pki/ca.pem" -CAkey "$pki/ca.key" \
            -set_serial "0x$(openssl rand -hex 8)" -days 2 -extfile "$pki/$1.ext" -out "$pki/$1.pem" 2>/dev/null
    else
        openssl x509 -req -in "$pki/$1.csr" -signkey "$pki/$1.key" \
            -days 2 -extfile "$pki/$1.ext" -out "$pki/$1.pem" 2>/dev/null
    fi
}
leaf ca-signed DNS:localhost,IP:127.0.0.1 ca
leaf self DNS:localhost,IP:127.0.0.1 self
leaf other DNS:other.invalid ca
printf 'h2 ok\n' > "$tmp/h2root/h2.txt"

h2port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
nghttpd -a 127.0.0.1 -d "$tmp/h2root" "$h2port" "$pki/ca-signed.key" "$pki/ca-signed.pem" >/dev/null 2>&1 &
pids="$pids $!"
i=0
until python3 -I -c 'import socket,sys; socket.create_connection(("127.0.0.1",int(sys.argv[1])),1)' "$h2port" 2>/dev/null; do
    i=$((i + 1)); [ $i -lt 100 ] || { echo "FAIL nghttpd did not start"; exit 1; }
    sleep 0.1
done

# The HTTP/1.1 server counts hits, so every run gets a fresh one.
server=
start_server() {
    rm -f "$pki/ports"
    python3 -I tests/server.py "$pki" &
    server=$!
    pids="$pids $server"
    i=0
    while [ ! -s "$pki/ports" ]; do
        i=$((i + 1)); [ $i -lt 100 ] || { echo "FAIL server did not start"; exit 1; }
        sleep 0.1
    done
    ports="$(cat "$pki/ports") $h2port"
}
stop_server() { kill "$server"; wait "$server" 2>/dev/null || :; }

echo "== scenarios"
run_fetch() { # binary out
    start_server
    rc=0
    # shellcheck disable=SC2086
    "$1" "$pki/ca.pem" $ports "$tmp/dl" > "$2" 2>&1 || rc=$?
    stop_server
    return $rc
}
run_fetch "$tmp/fetch" "$tmp/transcript.txt" || { echo "FAIL fetch exited $?"; cat "$tmp/transcript.txt"; exit 1; }
if ! diff -u tests/expected.txt "$tmp/transcript.txt"; then
    echo "FAIL transcript differs from tests/expected.txt"
    exit 1
fi
test -z "$(ls -A "$tmp/dl")" || { echo "FAIL download files left behind"; ls "$tmp/dl"; exit 1; }
echo "PASS transcript matches tests/expected.txt ($(wc -l < tests/expected.txt) lines)"
python3 -I tests/grade.py tests/vectors.json "$tmp/transcript.txt"

echo "== mutants (each must fail the transcript)"
python3 -I tests/mutants.py "$here" "$tmp/mut" | while read -r name dir; do
    build "$dir" "$dir"
    if run_fetch "$dir/fetch" "$dir/out.txt" && diff -q tests/expected.txt "$dir/out.txt" >/dev/null; then
        echo "FAIL mutant $name survived"
        exit 1
    fi
    echo "PASS mutant $name killed: $(diff tests/expected.txt "$dir/out.txt" | grep '^>' | head -1)"
done

if [ "${1:-}" = --online ]; then
    echo "== imports (I01)"
    python3 -I imports/imports.py "$tmp/import"
fi
echo "PASS N07 host check"
