#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sh ../../runtime/start/guest/build.sh "$work" --signed-lookup
sh ../../runtime/start/fixtures/build.sh "$work"
ld64.lld -arch arm64 -platform_version macos 14 14 -no_uuid -adhoc_codesign \
  -no_function_starts -no_data_in_code_info -fixup_chains -dylib \
  -install_name /usr/lib/libSystem.B.dylib -compatibility_version 1 \
  -current_version 1 -o "$work/signed-lib" "$work/libsystem.o"
INVENTORY_FIXTURES="$work" cargo test --locked -- --include-ignored
