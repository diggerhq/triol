#!/bin/bash
set -euo pipefail
here=$(dirname "$(realpath "$0")")
root=$(realpath "$here/../..")
shell=${1:-dash}
case "$shell" in tcsh|dash) ;; *) echo "usage: $0 [tcsh|dash] [--verify]" >&2; exit 2;; esac
out=$(mktemp -d /tmp/i05-4.XXXXXXXX)
echo "Scratch and logs in $out"
cd "$out"
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1670716800
i01=(python3 -I "$root/policy/imports/imports.py" --root "$out")
if ! "${i01[@]}" import "$here/$shell.json" >import.log 2>&1; then
    head -1 import.log >&2
    grep -m1 ' ma.setp.c:' import.log >&2 || true
    tail -1 import.log >&2
    exit 1
fi
cat import.log
"${i01[@]}" check "third_party/$shell"
if [[ "$shell" != dash ]]; then
    echo "tcsh import now passes, review build profile before switching" >&2
    exit 1
fi
python3 -IB "$here/interfaces.py"
clang --version >toolchain.txt
ld64.lld --version >>toolchain.txt
for run in first second; do
    cp -R third_party/dash "$run"
    (
        cd "$run"
        # Use release Makefiles without invoking maintainer-mode autotools.
        touch aclocal.m4 configure config.h.in Makefile.in src/Makefile.in
        sh configure --disable-dependency-tracking >configure.log 2>&1
        cp "$here/profile/config.h" config.h
        mkdir -p headers/sys
        for name in alloca ctype dirent errno fcntl fnmatch getopt glob inttypes paths \
            pwd setjmp stdio stdlib string termios unistd sys/{ioctl,param,resource,stat,time,times,types,wait}; do
            echo '#include "target.h"' >"headers/$name.h"
        done
        # Native generators use Darwin signal numbers. All shell objects are target-only.
        make -j1 CC="clang -target arm64-apple-macos14 -nostdlibinc -I$here/profile -I$PWD/headers" \
            CFLAGS="-O2 -ffile-prefix-map=$PWD=." CPPFLAGS_FOR_BUILD="-I$here/profile" \
            LINK="python3 -I $here/inventory.py" \
            >make.log 2>&1
    )
done
cmp first/src/dash second/src/dash
cmp first/imports.json second/imports.json
cmp first/inventory.json second/inventory.json
sha256sum first/src/dash second/src/dash first/imports.json
audit=("$here/verifier.sh" --tbd kernel.tbd first/src/dash)
sed 's/, _write / /' system.tbd >removed.tbd
"${audit[@]}" --tbd removed.tbd >removed.json
python3 -I - <<'PY'
import json
from pathlib import Path
table = Path("first/imports.json")
expected = json.loads(table.read_bytes())
write, = [row for row in expected["imports"] if row["symbol"] == "_write"]
assert write["exported"]
write["exported"] = False
expected["imports"].sort(key=lambda r: (r["exported"], r["provider"], r["symbol"]))
assert expected == json.loads(Path("removed.json").read_bytes())
Path("forged.json").write_bytes(table.read_bytes().replace(b'"_write"', b'"_invented"'))
PY
if "${audit[@]}" --tbd system.tbd --verify forged.json 2>error; then exit 1; fi
grep -qx 'import table differs from regenerated inventory' error
echo 'PASS dash removed _write and fabricated row detected'
if [[ ${2:-} == --verify ]]; then
    diff -u "$here/imports.json" first/inventory.json
    echo 'PASS pinned dash inventory'
fi
