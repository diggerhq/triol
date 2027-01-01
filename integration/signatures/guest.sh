#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TIROL_C06_FIXTURES="$tmp/images"
C06_CSOPS=1 sh integration/signatures/build.sh "$TIROL_C06_FIXTURES"
cd "$TIROL_C06_FIXTURES"
python3 -I "$OLDPWD/integration/dynamic/tools/malform.py" libc06.dylib libc06-badfixup.dylib
cp c06prog.signed c06prog
cd "$OLDPWD"
for pair in signature-fixture:0 signature-bad-a:1 signature-bad-b:3; do
  cargo build --manifest-path integration/dynamic/kernel/Cargo.toml --locked --offline \
    --features "${pair%:*}" --target aarch64-unknown-none-softfloat
  python3 -I integration/signatures/guest.py "$tmp" "${pair#*:}"
done
