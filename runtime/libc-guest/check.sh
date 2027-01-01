#!/usr/bin/env bash
# Use an empty disposable directory. No writes to sibling trees in the checkout.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
here=$root/runtime/libc-guest
work=${WORK:-$(mktemp -d)}
mkdir -p "$work"
cd "$work"
echo "L05-6 work: $PWD"
if [[ ! -f .l056-built ]]; then
    [[ -z "$(ls -A)" ]] || { echo "WORK must be empty"; exit 1; }
    touch .l056-stage
    base=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["base"])' "$here/pins.json")
    git -C "$root" cat-file -e "$base^{commit}" 2>/dev/null || git -C "$root" fetch --depth=1 origin "$base"
    git -C "$root" archive "$base" | tar -x
    for pair in L05:libc L05-3:libc-stdio L05-4:libc-strings L06:libpthread L07:libmalloc; do
        sha=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$here/pins.json" "${pair%:*}")
        git -C "$root" cat-file -e "$sha^{commit}" 2>/dev/null || git -C "$root" fetch --depth=1 origin "$sha"
        git -C "$root" archive "$sha" "runtime/${pair#*:}" | tar -x
    done
    if [[ ${1:-} == --smoke ]]; then
        cp -r "$here" runtime/
        exec python3 -B runtime/libc-guest/smoke.py
    fi
    env -u WORK sh runtime/libc/build.sh
    sha256sum "$here/pins.json" > .l056-built
fi
sha256sum -c .l056-built
cp -r "$here" runtime/
export RUSTUP_TOOLCHAIN=1.90.0
B=$PWD/runtime/libc/build
podman run --rm -v "$B/darling:/src" -v "$B/bld:/bld" -v "$PWD:/w" -w /w \
    tirol-l05-darling python3 -I runtime/libc-guest/images.py
python3 -I runtime/libc-guest/grade.py
