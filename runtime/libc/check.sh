#!/bin/sh
# L05 offline check (CI): tool tests with negative controls, overlay and spec
# invariants, and the committed build evidence. Python 3 only.
#   L05_FETCH=1  also re-run the I01 import from GitHub and compare the lock
#   (the full build is build.sh: podman, ~60 submodules, ~15 min)
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
python3 -I "$HERE/tests/test_tools.py"
E=$HERE/evidence
grep -q '^positive: rc=0$' "$E/grade.txt"
grep -q '^L05-2 darling-libc: pass=[0-9]* fail=0 ' "$E/grade.txt"
grep -q '^negative: rc=1$' "$E/grade.txt"
grep -q '^FAIL stat.st_uid.offset: expected 16 observed 20$' "$E/grade.txt"
grep -q '^FAIL stat.st_gid.offset: expected 20 observed 16$' "$E/grade.txt"
if grep -q '^FAIL' "$E/abi.txt"; then
  echo "L05: FAIL in ABI evidence" >&2
  exit 1
fi
abi_pass=$(grep -c '^PASS' "$E/abi.txt")
echo "L05 evidence: $(grep '^L05-2 darling-libc' "$E/grade.txt"); abi $abi_pass pass"
if [ "${L05_FETCH:-0}" = 1 ]; then
  tmp=$(mktemp -d "$ROOT/.l05-import.XXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  python3 -I "$ROOT/policy/imports/imports.py" --json import "$HERE/import/darling-libc.json" \
    --dest "$(basename "$tmp")/darling-libc" > "$tmp/import.json"
  python3 -I "$HERE/tools/lock.py" check "$HERE/import/darling-libc.lock" "$tmp/import.json"
fi
echo "L05 check: ok"
