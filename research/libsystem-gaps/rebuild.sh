#!/usr/bin/env bash
# Run in a trusted checkout. Keep all builds outside the repository.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=$(realpath "${1:?new scratch directory}")
libc=$(realpath "${2:?path to #229 libsystem_c.dylib}")
echo "9923d6536b03c1ffa62ed32757c5d06e07d8ff755fff853035a5f5e09fd9c8bb  $libc" | sha256sum -c -
mkdir "$out"
extract() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$1"
    git archive "$@" | tar -xC "$out"
}
extract aa8d826c19746caf7c1bfa0f4362abfeadb0a585 runtime spec/arm64 integration/dynamic policy
extract 11a55a129bcd8b9455b5c0d964cffeb07ff916d7 runtime/tbd
extract d95817484cbd31a173a1638c31a165763827cbab research/libsystem-owners/owners.tsv
extract af357169d3d8585817ec390da8c3783804ee28ca runtime/libpthread
extract 265c624e5dc7f91a4da16bde7e2a89556c98962b runtime/libmalloc
extract 198ffbc1de5a6904f4cc9e3dfd6e46e185133ed9 runtime/dispatch/vectors/interfaces.json
mv "$out/runtime/dispatch/vectors/interfaces.json" "$out/base.json"
extract 86d99d5887ebddabafa394971c397d4779d06501 runtime/dispatch
extract aa10a7d7faae0c324b05a26aaa58f579f5687dbe integration/jobctl/probe.c
extract a4acc1d8af2a1f9e46be14b26b3bc593808ee5df research/shell-alt
extract 3911e54e7e816dfc79c18c1740ddaf8c8a893acf integration/tlv-guest
extract eea716ee93153a793f771791ff013f95d085fcac integration/spawn-guest
extract 80279cb1b27a582753b050e3d0190afe2827bbe2 integration/dispatch-guest
extract bf58df140a9124fca97271ea7947b6fefc143408 integration/rung5/draft/images.json
gitdir=$(git rev-parse --absolute-git-dir)
git cat-file -e e7eaa63b9fc89b5db43ca8c56fb186baa146af18 || git fetch origin e7eaa63b9fc89b5db43ca8c56fb186baa146af18
cd "$out"
mkdir images
GIT_DIR="$gitdir" research/shell-alt/build.sh dash --verify | tee dash.log
cp "$(sed -n 's/^Scratch and logs in //p' dash.log)/first/src/dash" images/
bash integration/tlv-guest/build.sh "$out/images"
sh integration/dynamic/fixtures/build.sh "$out/images"
d=integration/spawn-guest
for name in spawn probe; do
    src=spawn.c
    libs=("$d/libSystem.tbd")
    if [[ $name == probe ]]; then
        src=probe.S
        libs=(images/libSystem.B.dylib images/libc06.dylib)
    fi
    clang --target=arm64-apple-macos14 -O2 -Wall -Wextra -ffreestanding -fno-builtin \
        -fno-stack-protector -c "$d/$src" -o main.o
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
        -no_function_starts -no_data_in_code_info -no_fixup_chains -pagezero_size 0x4000 \
        -o "images/$name" main.o "${libs[@]}"
    python3 -I runtime/start/tools/round_linkedit.py "images/$name"
done
python3 -IB - <<'PY'
import runpy
from pathlib import Path
for name in ("libsystem_kernel", "libpthread", "dispatch"):
    module = runpy.run_path(f"runtime/{name}/tools/run.py")
    if name == "dispatch":
        module["build_dylib"](str(Path.cwd()))
    else:
        module["build"](str(Path(name).resolve()), None)
PY
python3 -I runtime/libmalloc/tools/dylib.py malloc
python3 -I runtime/libm/tools/build.py --out "$out/math"
for lib in "$libc" images/libSystem.B.dylib math/*.dylib libsystem_kernel/*.dylib libpthread/*.dylib malloc/*.dylib libdispatch.dylib images/libc06.dylib; do
    python3 -I runtime/tbd/generate.py "$lib" "$(basename "$lib" .dylib).tbd"
done
bash "$here/dispatch.sh"
clang --target=arm64-apple-macos14 -std=c11 -O1 -ffreestanding -fno-stack-protector \
    -c integration/jobctl/probe.c -o job.o
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -pagezero_size 0x4000 \
    -o images/jobctl job.o control/libSystem.B.dylib
python3 -I runtime/start/tools/round_linkedit.py images/jobctl
curl -fsSL https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-arm64 -o images/jq
echo '2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e  images/jq' | sha256sum -c -
