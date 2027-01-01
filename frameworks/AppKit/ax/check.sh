#!/bin/sh
# U11 host check: builds the AX layer on the stub AppKit/Foundation (tests/),
# runs the client unit checks, the unimplemented-entry trap, and grades the
# stand-in's AX tree against the Mac captures. No network, no QEMU.
#   OBJC_LIBS  link flags for an Objective-C runtime (default -l:libobjc.so.4,
#              GCC's runtime as Debian ships it; GNUstep libobjc2 also works)
#   U11_OUT    keep build products and evidence here (default: temp dir)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=${U11_OUT:-$(mktemp -d)}
[ -n "${U11_OUT:-}" ] || trap 'rm -rf "$out"' EXIT
mkdir -p "$out"
cd "$here"
libs=${OBJC_LIBS:--l:libobjc.so.4}
cc=${CC:-clang}
src="NSAccessibility.m AXUIElement.m AXServer.m tests/Foundation/Foundation.m tests/AppKit/AppKit.m"
build() {
    # shellcheck disable=SC2086
    $cc -fobjc-runtime=gcc -std=gnu11 -Wall -Wextra -Werror -Itests -I. $src "tests/$1.m" $libs -o "$out/$1"
}
build client
build standin

echo "== client"
"$out/client"

echo "== trap"
rc=0
"$out/client" trap 2>"$out/trap.err" || rc=$?
test "$rc" = 77
grep -Fx 'T0 UNSUPPORTED 0 ax_set_attribute_value' "$out/trap.err"

echo "== grade against Mac captures"
cd "$root"
python3 "$here/tests/grade.py" "$out/standin" --out "$out/host-run.json"
echo "PASS U11 host check (evidence: $out/host-run.json)"
