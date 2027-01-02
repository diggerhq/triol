#!/bin/sh
# U14 test command. Usage: ./check.sh [--offline]
#   --offline: unit tests and negative controls, then round-trip every committed
#              bind through swift-demangle (no archives, no network).
#   default  : the same, then fetch the 18 SwiftUI apps of E01 into
#              $TIROL_V2_CACHE (default ~/.cache/tirol-v2-targets, never the repo),
#              re-inventory them with E01's tools into a temp dir (each detail must
#              hash to E01's committed detail_sha256) and require binds.json,
#              runtime.json and SUMMARY.md to regenerate byte for byte.
# Needs python3 and swift-demangle (PATH, $SWIFT_DEMANGLE, or Debian's swiftlang at
# /usr/libexec/swift/bin). The default mode also needs what E01 needs: 7-Zip
# (7zz or 7z), tar with bzip2, llvm-nm and llvm-objdump.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
command -v python3 >/dev/null || { echo "check.sh: missing tool python3" >&2; exit 2; }
sd=${SWIFT_DEMANGLE:-$(command -v swift-demangle || echo /usr/libexec/swift/bin/swift-demangle)}
[ -x "$sd" ] || { echo "check.sh: missing swift-demangle" >&2; exit 2; }
"$sd" --version 2>/dev/null | head -1 || true
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
python3 -I tools/binds.py verify
[ "${1:-}" = "--offline" ] && exit 0
command -v 7zz >/dev/null || command -v 7z >/dev/null || { echo "check.sh: missing 7-Zip (7zz or 7z)" >&2; exit 2; }
for t in tar bzip2 llvm-nm llvm-objdump; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
apps=$(python3 -I -c 'import json;print(" ".join(json.load(open("binds.json"))["apps"]))')
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
e01="$here/../v2-targets"
# shellcheck disable=SC2086
python3 -I "$e01/tools/acquire.py" $apps
# shellcheck disable=SC2086
python3 -I "$e01/tools/inventory.py" --out "$tmp" $apps
python3 -I tools/binds.py build --detail "$tmp"
