#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
swift=${SWIFT_LIB:-/usr/libexec/swift/lib/swift}
mkdir "$tmp/objc"
ln -s /usr/include/Block.h "$tmp/objc/blocks_runtime.h"
if [ "${TIROL_NETWORK_CONNECTIONS:-0}" = 1 ]; then
    CFLAGS="${CFLAGS:-} -DTIROL_NETWORK_CONNECTIONS"
    LC_ALL=C sort exports.txt connection.exports > "$tmp/expected"
else
    cp exports.txt "$tmp/expected"
fi
clang ${CFLAGS:-} $(gnustep-config --objc-flags) -fblocks -Werror -I"$tmp" \
    -I"$(gcc -print-file-name=include)" -I"$swift" -MF "$tmp/deps" \
    network.m test.m -L"$swift/linux" -Wl,-rpath,"$swift/linux" \
    -lBlocksRuntime -ldispatch $(gnustep-config --base-libs) -o "$tmp/test"
"$tmp/test"
nm -g --defined-only "$tmp/test" | awk '$3 ~ /^(nw_|NW_|tirol_nw_)/ {print "_" $3}' | LC_ALL=C sort > "$tmp/api"
diff -u "$tmp/expected" "$tmp/api"
