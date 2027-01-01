#!/bin/sh
# A03 test command. Usage: ./check.sh [--offline]
#   default : unit tests + fetch vendor artifacts to $A03_ARTIFACT_DIR (default $TMPDIR/a03-artifacts),
#             verify digests, re-run the three readers and diff against committed inventory.
#   --offline: unit tests and manifest/holdout checks only.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
if [ "${1:-}" != "--offline" ]; then
  A03_ARTIFACT_DIR=${A03_ARTIFACT_DIR:-${TMPDIR:-/tmp}/a03-artifacts}
  export A03_ARTIFACT_DIR
  "$here/acquire.sh" jq-1.8.2-macos-arm64 "$A03_ARTIFACT_DIR" >/dev/null
  # negative sibling: same release, wrong architecture (published digest checked too)
  f="$A03_ARTIFACT_DIR/jq-macos-amd64"
  [ -f "$f" ] || curl -fsSL --retry 3 -o "$f" https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-amd64
  echo "e94b266e3c26690550006abe63152b782280f4e14374accdf04cbde844f00bc0  $f" | sha256sum -c --quiet
  python3 -I "$here/tools/families.py" "$here/inventory/jq-1.8.2-macos-arm64.json" | cmp - "$here/inventory/jq-1.8.2-macos-arm64.families.json"
fi
cd "$here" && python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
