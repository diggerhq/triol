#!/bin/sh
# U10-4-2 test command. Usage: ./check.sh [--offline]
#   default  : unit tests and the planted-fixture negative control, then fetch
#              every pinned E01 archive into $TIROL_V2_CACHE (default
#              ~/.cache/tirol-v2-targets, never the repo), verify sha256,
#              rescan and require byte equality with names.tsv, apps.tsv and
#              custom.tsv (DRIFT <file> otherwise).
#   --offline: unit tests and the negative control only (no network).
# Needs python3; the full run also needs curl, 7-Zip (7zz or 7z) and tar with bzip2.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
[ "${1:-}" = "--offline" ] && exit 0
command -v 7zz >/dev/null || command -v 7z >/dev/null || { echo "check.sh: missing 7-Zip (7zz or 7z)" >&2; exit 2; }
for t in curl tar bzip2; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
python3 -I tools/demand.py --check
