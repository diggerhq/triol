#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# Inputs are the ARM64 objects built by cross.sh. Never ship the diagnostic
# dylibs. The nine-symbol consumer always links with -undefined error.
set -eu
cd "$(dirname "$0")"
out=$1
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export LC_ALL=C
llvm-nm -uj "$out/nine.o" | sort > "$out/nine.api"
grep -vE '^(_nw_connection_create|_nw_endpoint_get_port|_tirol_nw_establishment_report_create)$' \
    connection.exports > "$scratch/expected"
diff -u "$scratch/expected" "$out/nine.api"
test "$(wc -l < "$out/nine.api")" -eq 9
link() {
    "${LD64:-ld64.lld}" -dylib -arch arm64 -platform_version macos 14 27 -Z \
        -ignore_auto_link -fixup_chains -no_uuid -undefined error "$@"
}
# SDK-free mode permits unresolved platform imports only inside the
# temporary producer. No Network reference may be supplied externally.
llvm-nm -uj "$out/network.o" > "$out/platform.api"
if grep -E '^_(NW_|nw_|tirol_nw_)' "$out/platform.api"; then exit 1; fi
sed 's/^/-U /' "$out/platform.api" > "$scratch/platform"
sdk=${3:-}
provider() {
    if [ -n "$sdk" ]; then
        set -- "$1" -syslibroot "$sdk" "$sdk/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation" \
            "$sdk/usr/lib/libobjc.A.dylib" "$sdk/usr/lib/libSystem.B.dylib"
    else
        set -- "$1" @"$scratch/platform"
    fi
    exports=$1
    shift
    link -install_name /System/Library/Frameworks/Network.framework/Versions/A/Network \
        -exported_symbols_list "$exports" "$out/network.o" "$@" -o "$scratch/Network"
}
consumer() {
    link "$out/nine.o" "$1" -o "$scratch/webkit"
}
if [ -n "${2:-}" ]; then consumer "$2"; fi
provider "$out/exports.txt"
consumer "$scratch/Network"
# The TCP implementation cannot satisfy WebTransport group creation.
for unsupported in _nw_parameters_create_webtransport_http _nw_quic_set_max_datagram_frame_size _nw_connection_group_extract_connection; do
    if link "$out/nine.o" "$scratch/Network" -u "$unsupported" -o "$scratch/quic" > "$scratch/errors" 2>&1; then
        echo "Unexpected WebTransport export $unsupported" >&2
        exit 1
    fi
    grep -Fq "undefined symbol: $unsupported" "$scratch/errors"
done
while read -r symbol; do
    grep -Fvx "$symbol" "$out/exports.txt" > "$scratch/reduced"
    provider "$scratch/reduced"
    if consumer "$scratch/Network" > "$scratch/errors" 2>&1; then
        echo "Unexpected success without $symbol" >&2
        exit 1
    fi
    sed -n 's/^.*undefined symbol: //p' "$scratch/errors" > "$scratch/missing"
    test "$(cat "$scratch/missing")" = "$symbol" || { cat "$scratch/errors"; exit 1; }
done < "$out/nine.api"
echo "PASS strict ARM64 consumer with nine independent omissions and three unsupported QUIC/WebTransport controls"
