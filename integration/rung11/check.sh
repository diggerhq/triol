#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
here=integration/rung11
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
guest=0ac5b8f7ce8db3b1c337a765a824d96fde113d1f
gpu=392b0585cbc33506a24c23e70b22acc3a3198b6b
for rev in "$guest" "$gpu"; do
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
done
mkdir "$work/src" "$work/gpu"
git archive "$gpu:integration/rung10" gpu-qemu | tar -x -C "$work/gpu"
git archive "$guest" | tar -x -C "$work/src"
# The pinned check leaves the absolute-install-name control in its kernel.
# Rebuild with its original hello.macho after the baseline and both controls.
GIT_DIR=$(git rev-parse --absolute-git-dir) TMPDIR="$work" \
    "$work/src/integration/cg-hello/check.sh" | tee "$work/upstream.log"
out=$(sed -n '1s/^Artifacts: //p' "$work/upstream.log")
[[ "$out" == "$work"/tmp.* ]]
cp "$out/hello.macho" "$out/fixtures/c06prog"
TIROL_C06_FIXTURES="$out/fixtures" cargo build --offline --locked \
    --manifest-path "$work/src/integration/dynamic/kernel/Cargo.toml" \
    --target aarch64-unknown-none-softfloat --target-dir "$out/kernel"
ln -s "$out/kernel/aarch64-unknown-none-softfloat/debug/tirol-dynamic" "$work/hello.elf"
ln -s "$out/qa/hello-tirol-text" "$work/text"
python3 - "$out/clean.ppm" "$work/frame.rgba" <<'PY'
import sys
from pathlib import Path
from PIL import Image
with Image.open(sys.argv[1]) as image:
    Path(sys.argv[2]).write_bytes(image.crop((32, 24, 672, 184)).convert("RGBA").tobytes())
PY
RUNG11_RGBA="$work/frame.rgba" "$here/tests/build.sh" "$work"
python3 -B -m integration.rung11.tests.controls "$work"
