#!/bin/sh
# P01 checks on Linux (no Mac needed). --offline skips fetching zlib and the host run.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
python3 "$here/workload.py" verify
if [ "${1:-}" != "--offline" ] && command -v cc >/dev/null && command -v make >/dev/null; then
  dl=${TMPDIR:-/tmp}/p01-src; mkdir -p "$dl"
  t="$dl/zlib-1.3.1.tar.gz"
  url=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["source"]["url"])' "$here/job.json")
  want=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["source"]["sha256"])' "$here/job.json")
  [ -f "$t" ] || { curl -fsSL --retry 3 -o "$t.part" "$url"; mv "$t.part" "$t"; }
  got=$(sha256sum "$t" | cut -d' ' -f1)
  [ "$got" = "$want" ] || { echo "DIGEST MISMATCH $t: got $got want $want" >&2; exit 1; }
  export P01_TARBALL="$t"
fi
cd "$here"
exec python3 -m unittest -v test_workload
