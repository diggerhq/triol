#!/bin/bash
set -euo pipefail
here=$(dirname "$(realpath "$0")")
root=$(realpath "$here/../..")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
cat >system.tbd <<'TBD'
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: /usr/lib/libSystem.B.dylib
exports:
  - targets: [ arm64-macos ]
    symbols: [ _malloc, dyld_stub_binder ]
...
TBD
sed 's|/usr/lib/libSystem.B|/usr/lib/system/libsystem_kernel|;s/_malloc, dyld_stub_binder/_read/' system.tbd >kernel.tbd
cat >probe.c <<'C'
extern void *malloc(unsigned long);
extern long read(int, void *, unsigned long);
int main(void) { return read(0, malloc(1), 1) != 1; }
C
for dir in first second; do
    mkdir "$dir"
    (cd "$dir"
     clang -target arm64-apple-macos11 -c ../probe.c -o probe.o
     ld64.lld -arch arm64 -platform_version macos 11 11 -o probe probe.o ../system.tbd ../kernel.tbd)
done
cmp first/probe second/probe
audit() {
    "$here/verifier.sh" --tbd system.tbd --tbd kernel.tbd first/probe "$@"
}
audit >before.json
audit --verify before.json
sed -i 's/_malloc, //' system.tbd
audit >after.json
python3 -I - <<'PY'
import json
from pathlib import Path
def rows(name):
    return json.loads(Path(name).read_text())["imports"]
system = "/usr/lib/libSystem.B.dylib"
kernel = "/usr/lib/system/libsystem_kernel.dylib"
before = rows("before.json")
assert [(r["symbol"], r["provider"], r["exported"]) for r in before] == [
    ("_malloc", system, True), ("dyld_stub_binder", system, True), ("_read", kernel, True)]
assert [r["symbol"] for r in rows("after.json") if not r["exported"]] == ["_malloc"]
Path("forged.json").write_text(Path("after.json").read_text().replace("_malloc", "_invented"))
PY
if audit --verify forged.json 2>error; then exit 1; fi
grep -qx 'import table differs from regenerated inventory' error
echo 'PASS identical arm64 macOS probes, two providers, removed _malloc and forged row detected'

if [[ ${1:-} == --provisional ]]; then
    rev=11a55a129bcd8b9455b5c0d964cffeb07ff916d7
    git -C "$root" show "$rev:runtime/tbd/libSystem.B.tbd" >system.tbd
    git -C "$root" show "$rev:runtime/tbd/libsystem_kernel.tbd" >kernel.tbd
    audit
    if ld64.lld -arch arm64 -platform_version macos 11 11 -o real first/probe.o system.tbd kernel.tbd 2>link.log; then
        echo "unexpected link success with $rev" >&2
        exit 1
    fi
    cat link.log
    grep -q 'undefined symbol: _malloc' link.log
fi
