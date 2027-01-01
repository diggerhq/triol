#!/bin/bash
set -euo pipefail
here=$(dirname "$(realpath "$0")")
root=$(realpath "$here/../..")
shell=${1:-dash}
case "$shell" in tcsh|dash) ;; *) echo "usage: $0 [tcsh|dash]" >&2; exit 2;; esac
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
system="$root/runtime/tbd/libSystem.tbd"
kernel="$root/runtime/tbd/libsystem_kernel.tbd"
for file in "$system" "$kernel"; do
    if [[ ! -s "$file" ]]; then echo "BLOCKED missing $file" >&2; exit 1; fi
done
: "${DARLING_SYSROOT:?absolute I02 open header root required}"
: "${DARLING_LD:?absolute I02 ld64 required}"
[[ -d "$DARLING_SYSROOT/usr/include" && -x "$DARLING_LD" ]]
export CC="clang -target arm64-apple-macos11 -isysroot $DARLING_SYSROOT --ld-path=$DARLING_LD"
export LDFLAGS="-nostdlib -Wl,-no_uuid" LIBS="$system $kernel"
clang --version >toolchain.txt
sha256sum "$DARLING_LD" "$system" "$kernel" >>toolchain.txt
exe=src/dash
if [[ "$shell" == tcsh ]]; then exe=tcsh; fi
for run in first second; do
    cp -R "third_party/$shell" "$run"
    (
        cd "$run"
        export CFLAGS="-O2 -ffile-prefix-map=$PWD=."
        sh configure --build=x86_64-pc-linux-gnu --host=aarch64-apple-darwin20 \
            --cache-file=config.cache >configure.log 2>&1
        make -j1 >make.log 2>&1
    )
done
cmp "first/$exe" "second/$exe"
audit=("$here/verifier.sh" --tbd "$system" --tbd "$kernel" "first/$exe")
"${audit[@]}" >imports.json
"${audit[@]}" --verify imports.json
sha256sum "first/$exe" "second/$exe" imports.json
