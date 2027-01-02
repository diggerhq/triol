#!/bin/bash
# Fetch into a new scratch tree. Never configure unverified sources.
set -euo pipefail
here=$(dirname "$(realpath "$0")")
root=$(realpath "$here/../..")
out=$(mktemp -d /tmp/i05-2.XXXXXXXX)
echo "Scratch and logs in $out"
cd "$out"
i01=(python3 -I "$root/policy/imports/imports.py" --root "$out")
"${i01[@]}" import "$here/zsh.json" >import.log 2>&1 || {
    head -n 2 import.log >&2
    grep -m1 ' Src/main.c:' import.log >&2 || true
    tail -n 1 import.log >&2
    exit 1
}
"${i01[@]}" check third_party/zsh
test -s third_party/zsh/PROVENANCE.json
test -s third_party/zsh/NOTICE
test -s third_party/zsh/LICENCE

: "${DARLING_SYSROOT:?I02 open headers required}"
: "${DARLING_LD:?I02 ld64 path required}"
: "${TIROL_TBDS:?directory containing Tirol libSystem.tbd and libsystem_kernel.tbd required}"
system=$TIROL_TBDS/libSystem.tbd
kernel=$TIROL_TBDS/libsystem_kernel.tbd
test -s "$system" && test -s "$kernel" || exit 1
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1653264000
export CC="clang -target arm64-apple-macos11 -isysroot $DARLING_SYSROOT --ld-path=$DARLING_LD"
export LDFLAGS="-nostdlib -Wl,-no_uuid"
export LIBS="$system $kernel"
clang --version > toolchain.txt
for run in first second; do
    cp -R third_party/zsh "$run"
    (
        cd "$run"
        export CFLAGS="-O2 -ffile-prefix-map=$PWD=."
        ./configure --build="$(sh ./config.guess)" --host=aarch64-apple-darwin20 \
            --cache-file=config.cache --disable-dynamic --disable-gdbm \
            --disable-pcre --disable-cap > configure.log 2>&1
        make -j1 > make.log 2>&1
    )
done
cmp first/Src/zsh second/Src/zsh
audit=(python3 -I "$here/imports.py" --tbd "$system" --tbd "$kernel" first/Src/zsh)
"${audit[@]}" > imports.json
"${audit[@]}" --verify imports.json
