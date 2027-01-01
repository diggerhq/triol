#!/bin/bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
export PATH=/usr/lib/llvm-19/bin:$PATH
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT

unpack() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch -q --depth=1 origin "$1"
    git archive "$@" | tar -xC "$w"
}
unpack b396f813312ac5f0c22b55dd3b049c4accd6c1ef runtime/objc
unpack 7c17daec460dc9ae0cbcf298e2235418af3d301c research/objc-link-surface research/v2-demand/matrix.tsv
if [[ ${1:-} == --link ]]; then
    unpack afc9315a099e2fa00bd6de44c5afcd51a897a235 research/foundation-choice
fi
cd "$w"
python3 -I runtime/objc/tools/build.py
python3 -I "$here/test_grade.py"
cmp grade.tsv "$here/grade.tsv"
if [[ ${1:-} == --link ]]; then
    sh research/foundation-choice/tools/fetch.sh "$w/src"
    bash "$here/relink.sh"
    cmp results/link.json "$here/link.json"
fi
