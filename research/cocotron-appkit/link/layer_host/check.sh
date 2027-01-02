#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
clang $(gnustep-config --objc-flags) -I"$(gcc -print-file-name=include)" \
    -MF "$tmp/test.d" -Werror -DTIROL_LAYER_TEST $(pkg-config --cflags cairo) \
    ${CFLAGS:-} LayerHost.m test_adapter.m test.m -o "$tmp/test" \
    $(gnustep-config --base-libs) $(pkg-config --libs cairo)
"$tmp/test"
