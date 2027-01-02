#!/usr/bin/env bash
# Optional from-scratch rebuilds for #229 and #430. Run from repo root.
set -euo pipefail
work=$(realpath "${1:?new directory}")
mkdir "$work"
extract() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$1"
    git archive "$@" | tar -xC "$work"
}
case ${2:?libc or tools} in
    libc)
        extract 4da6297dcfc218c95a6052d22f229d766e9bac47 runtime/libc research/darling-userland policy research/v2-demand/matrix.tsv
        extract aa8d826c19746caf7c1bfa0f4362abfeadb0a585 runtime/libc-abi
        cd "$work"
        JOBS=4 runtime/libc/build.sh
        ;;
    tools)
        extract 919d184d09f91a974b616b9be81dac6490956789 research/darling-userland
        cd "$work/research/darling-userland"
        # #430 replay.sh narrows only the scratch Ninja goal list.
        sed -i '/^ninja -C /s| > | echo ls cat src/external/libsystem/libSystem.B.dylib src/external/libresolv/libresolv.9.dylib > |' build.sh
        JOBS=12 DARLING_REV=2e20fd3dfb6c93ffa52a38288c779be77bd256a0 COMPONENTS=cli ./run.sh "$work/out"
        for name in shell_cmds/echo file_cmds/ls text_cmds/cat; do
            test -s "$work/out/build/src/external/$name"
        done
        ;;
    *) exit 2 ;;
esac
