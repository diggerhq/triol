#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(realpath "${1:?fresh scratch path outside repo}")
"$here/compose.sh" "$work"
cp "$here"/{build.sh,cases.json,record.py} "$work/"
if [[ -z ${BUILD:-} ]]; then
    # Restrict Ninja's goal list in the scratch recipe. No change to inputs,
    # compile/link commands, pin checks or I02's Swift exclusion.
    recipe="$work/research/darling-userland"
    sed -i '/^ninja -C /s| > | echo ls cat src/external/libsystem/libSystem.B.dylib src/external/libresolv/libresolv.9.dylib > |' "$recipe/build.sh"
    JOBS=16 DARLING_REV=2e20fd3dfb6c93ffa52a38288c779be77bd256a0 COMPONENTS=cli \
        "$recipe/run.sh" "$work/i02"
    BUILD="$work/i02/build"
fi
docker run --rm -v "$work:/work" -v "$(realpath -e "$BUILD"):/inputs:ro" -w /work \
    docker.io/library/debian:trixie bash -ec '
        apt-get update -qq
        DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
            clang-19 llvm-19 lld-19 cargo rustc qemu-system-arm python3 gcc libc6-dev make >/dev/null
        ./build.sh
        python3 -I record.py /inputs results
    '
"$here/check.sh" "$work/results"
