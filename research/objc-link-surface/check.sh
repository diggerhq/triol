#!/bin/sh
# N01-3 test command. Usage: ./check.sh [--offline]
#   --offline: python3 only. Reruns tbd.py and closure.py against the
#              committed inputs (byte equality, so every count is checked),
#              rejects an edited count, and checks that a stub without
#              _objc_msgSend / _objc_getClass names it unresolved.
#   default  : also links tests/smoke.s (original asm calling objc_getClass
#              and objc_msgSend, referencing the NSObject class) with ld64.lld
#              against results/libobjc.tbd; must link and bind to
#              /usr/lib/libobjc.A.dylib. Removing either function from the
#              stub must fail the link naming it.
# The full Foundation link (darling objects) is ./reproduce.sh; it needs the
# network and a 1.7 GB source fetch, so it is not part of this check.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
[ -d /usr/lib/llvm-19/bin ] && PATH="/usr/lib/llvm-19/bin:$PATH"
python3 -I -W ignore::ResourceWarning -m unittest discover -s tests -v
[ "${1:-}" = "--offline" ] && exit 0

for t in ld64.lld llvm-mc llvm-nm; do
  command -v "$t" >/dev/null || { echo "check.sh: missing tool $t" >&2; exit 2; }
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 -I tests/fixtures.py results "$work" >/dev/null
llvm-mc -triple arm64-apple-macosx11 -filetype=obj -o "$work/smoke.o" tests/smoke.s
link() {
  ld64.lld -arch arm64 -platform_version macos 11.0 11.0 --error-limit=0 \
    -o "$work/smoke" "$work/smoke.o" "$1" "$work/libSystem.tbd"
}
link results/libobjc.tbd
for s in _objc_getClass _objc_msgSend '_OBJC_CLASS_$_NSObject'; do
  llvm-nm -m "$work/smoke" | grep -qF "external $s (from libobjc)" \
    || { echo "check.sh: $s not bound to libobjc" >&2; exit 1; }
done
echo "smoke: linked; _objc_getClass, _objc_msgSend, _OBJC_CLASS_\$_NSObject from libobjc"
for s in _objc_msgSend _objc_getClass; do
  grep -vxF "      - '$s'" results/libobjc.tbd > "$work/mut.tbd"
  if link "$work/mut.tbd" > "$work/neg.log" 2>&1; then
    echo "check.sh: link succeeded without $s in the stub" >&2; exit 1
  fi
  grep -qxF "ld64.lld: error: undefined symbol: $s" "$work/neg.log" \
    || { echo "check.sh: link failed without naming $s" >&2; cat "$work/neg.log" >&2; exit 1; }
  echo "negative: stub without $s -> undefined symbol: $s"
done
