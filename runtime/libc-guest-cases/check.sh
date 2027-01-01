#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
work=${WORK:-$(mktemp -d)}
mkdir -p "$work"
cd "$work"
echo "L05-6-2 scratch: $PWD"
[[ -z $(ls -A) ]] || { echo 'WORK must be empty'; exit 1; }
touch .l056-stage
stage() {
    local sha
    sha=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$1" "$2")
    git -C "$root" cat-file -e "$sha^{commit}" 2>/dev/null || git -C "$root" fetch --depth=1 origin "$sha"
    git -C "$root" archive "$sha" ${3:+"$3"} | tar -x
}
stage "$here/pins.json" C06-1
stage "$here/pins.json" C01 fixtures/native
stage "$here/pins.json" L06-1 runtime/libplatform
stage "$here/pins.json" L05-6 runtime/libc-guest
for pair in L05:libc L05-3:libc-stdio L05-4:libc-strings L06:libpthread L07:libmalloc; do
    stage runtime/libc-guest/pins.json "${pair%:*}" "runtime/${pair#*:}"
done
env -u WORK sh runtime/libc/build.sh
