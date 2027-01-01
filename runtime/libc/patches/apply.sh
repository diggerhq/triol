#!/bin/sh
# L05 build-time patch to darlinghq/darling 2e20fd3 (not committed upstream
# source; applied to the scratch checkout). The core component does not
# build the frameworks whose SDK headers verify_sdk_header_include() walks
# (WebKit, AppKit...), so the check is replaced by a status line.
set -eu
f=$1/CMakeLists.txt
grep -q '^	verify_sdk_header_include()$' "$f" || { echo "patch: anchor not found in $f"; exit 1; }
sed -i 's/^	verify_sdk_header_include()$/	message(STATUS "L05: SDK header check skipped (core only)")/' "$f"
