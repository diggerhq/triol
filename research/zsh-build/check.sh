#!/bin/bash
set -euo pipefail
here=$(dirname "$(realpath "$0")")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
cat > system.tbd <<'TBD'
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: /usr/lib/libSystem.B.dylib
exports:
  - targets: [ arm64-macos ]
    symbols: [ _write, _getpid, dyld_stub_binder ]
...
TBD
sed 's|/usr/lib/libSystem.B|/usr/lib/system/libsystem_kernel|' system.tbd > kernel.tbd
cat > main.c <<'C'
extern int getpid(void);
extern long write(int, const void *, unsigned long);
int main(void) { return write(1, "x", 1) + getpid(); }
C
for dir in first second; do
    mkdir "$dir"
    (cd "$dir"
     clang -target arm64-apple-macos11 -c ../main.c -o main.o
     ld64.lld -arch arm64 -platform_version macos 11 11 -o probe main.o ../system.tbd)
done
cmp first/probe second/probe
inventory() {
    python3 -I "$here/imports.py" --tbd system.tbd --tbd kernel.tbd first/probe "$@"
}
inventory > actual.json
inventory --verify actual.json
sed -i 's/_write, //g' system.tbd
inventory > missing.json
python3 -I - <<'PY'
import json
from pathlib import Path
def rows(name):
    return json.loads(Path(name).read_text())["imports"]
before = rows("actual.json")
assert [r["symbol"] for r in before] == ["_getpid", "_write", "dyld_stub_binder"]
assert all(r["exported"] and r["provider"] == "/usr/lib/libSystem.B.dylib" for r in before)
after = rows("missing.json")
assert [r["symbol"] for r in after if not r["exported"]] == ["_write"]
Path("forged.json").write_text(Path("missing.json").read_text().replace("_write", "_fake"))
PY
if inventory --verify forged.json 2> error; then exit 1; fi
grep -qx 'import table differs from regenerated inventory' error
sed -i '/^\.\.\./i reexported-libraries:\n  - targets: [ arm64-macos ]\n    libraries: [ /usr/lib/system/libsystem_kernel.dylib ]' system.tbd
inventory --verify actual.json
echo "PASS identical arm64 probes, three imports, removed export, restored reexport, forged row rejected"
