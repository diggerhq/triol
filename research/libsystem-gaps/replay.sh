#!/usr/bin/env bash
# Short verifier path. No candidate builds or container engine needed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=$(mktemp -d)
echo "Scratch: $out"
for pair in 3911e54e7e816dfc79c18c1740ddaf8c8a893acf:tlv-guest eea716ee93153a793f771791ff013f95d085fcac:spawn-guest; do
    rev=${pair%:*}
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
    git archive "$rev" "integration/${pair#*:}" | tar -xC "$out"
done
cd "$out"
bash integration/tlv-guest/build.sh "$out"
clang --target=arm64-apple-macos14 -O2 -Wall -Wextra -ffreestanding -fno-builtin \
    -fno-stack-protector -c integration/spawn-guest/spawn.c -o main.o
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -no_fixup_chains -pagezero_size 0x4000 \
    -o spawn main.o integration/spawn-guest/libSystem.tbd
python3 -I "$here/../../runtime/start/tools/round_linkedit.py" spawn
curl -fsSL https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-arm64 -o jq
echo '2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e  jq' | sha256sum -c -
"$here/check.sh" jq four spawn
