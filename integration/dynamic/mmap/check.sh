#!/usr/bin/env bash
# All specialization happens in disposable archives, never in the checkout.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../.."
stage=$(mktemp -d)
echo "mmap scratch $stage"
case ${1:-} in
    --probe|--regress|--row) ;;
    *) echo "usage: check.sh --probe|--regress|--row"; exit 2 ;;
esac
pin=18b056e7959f74dc12bbefc16b784134d6da5de3
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
git clone -q --shared --no-checkout . "$stage/pins"
git -C "$stage/pins" remote set-url origin "$(git remote get-url origin)"
git -C "$stage/pins" checkout -q "$pin" -- runtime/libc-guest-cases
work=$stage/work
WORK="$work" "$stage/pins/runtime/libc-guest-cases/check.sh" --test
guest() {
    podman run --rm -v "$here:/d:ro" -v "$work:/w" -w /w vmtest "$@"
}
if [[ $1 != --row ]]; then guest python3 -I /d/wire.py; fi
case $1 in
    --probe)
        guest python3 -I smoke.py
        guest python3 -I /d/probe.py ;;
    --regress)
        guest integration/dynamic/check.sh
        # Reproduce check-pthread.sh's baseline with #352's own pins.
        pt=$stage/pthread
        mkdir "$pt"
        touch "$pt/.l056-stage"
        archive() {
            local sha
            sha=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))[sys.argv[2]])' \
                "$work/runtime/libc-guest/pins.json" "$1")
            git -C "$stage/pins" cat-file -e "$sha^{commit}" 2>/dev/null ||
                git -C "$stage/pins" fetch --depth=1 origin "$sha"
            git -C "$stage/pins" archive "$sha" ${2:+"$2"} | tar -C "$pt" -x
        }
        archive base
        for pair in L05:libc L05-3:libc-stdio L05-4:libc-strings L06:libpthread L07:libmalloc; do
            archive "${pair%:*}" "runtime/${pair#*:}"
        done
        cp -r "$work/runtime/libc-guest" "$pt/runtime/"
        podman run --rm -v "$work:/reg:ro" -v "$pt:/w" -w /w vmtest bash -ec \
            'python3 -B runtime/libc-guest/smoke.py; python3 -I /reg/integration/dynamic/tools/pthread.py' ;;
    --row)
        cd "$work"
        env -u WORK JOBS="${JOBS:-6}" sh runtime/libc/build.sh
        B=$PWD/runtime/libc/build
        podman run --rm -v "$B/darling:/src" -v "$B/bld:/bld" -v "$PWD:/w" -w /w \
            tirol-l05-darling python3 -I build_images.py
        sha256sum images/stdio
        guest python3 -c 'import run
run.launch("stdio")
before = run.grade.boot("baseline", 0)
print("baseline", before)
assert before[-2:] == ("T0 FAULT 1 BREAKPOINT", ["T0 UNSUPPORTED 1 bsd_197"])'
        guest python3 -I /d/wire.py
        guest python3 -I /d/replay.py ;;
esac
