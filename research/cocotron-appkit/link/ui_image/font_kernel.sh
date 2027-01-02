#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Build a fresh standalone sample-files kernel without changing the checkout.
set -euo pipefail
mkdir "$1"
out=$(realpath "$1")
mkdir "$out/tree" "$out/seeded"
git -C "$(git rev-parse --show-toplevel)" archive a2f348f6b10fbed1b35995ed798875ef5345198f | tar -xC "$out/tree"
root=$(git rev-parse --show-toplevel)
cd "$out"
if [[ ${C05_REPEAT:-0} == 1 ]]; then
    repeat=5dc96bd4400a3420469e84abb3c1d5b78cf9b30d
    git -C "$root" diff "$repeat^" "$repeat" -- desktop/compositor/src/scene.rs runtime/start/fixtures/xrgb.{c,h} runtime/start/harness/{display,unix}.rs | git -C tree apply -
    h=tree/runtime/start/harness
    sed -i '/^\[features\]$/a repeat-display = ["display"]' "$h/Cargo.toml"
    sed -i '/^cargo build /i set -- "$@" --features repeat-display' "$h/build.sh"
fi
cd tree/runtime/start
cp /usr/share/fonts/truetype/dejavu/DejaVuSans{,-Bold}.ttf fixtures/
sha256sum -c <<CHECK
ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280  fixtures/DejaVuSans.ttf
5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895  fixtures/DejaVuSans-Bold.ttf
CHECK
python3 - <<'PY'
p='harness/files.rs'
s=open(p).read()
i=s.index('        fs.close(p, fd)')
s=s[:i]+'''        for (name, data) in [
            (b"sample/regular.ttf".as_slice(), include_bytes!("../fixtures/DejaVuSans.ttf").as_slice()),
            (b"sample/bold.ttf".as_slice(), include_bytes!("../fixtures/DejaVuSans-Bold.ttf").as_slice()),
        ] {
            let fd = fs.open(p, AT_FDCWD, name, O_CREAT | O_WRONLY, 0o644)?;
            if fs.write(p, fd, data)? != data.len() { return Err(Errno::ENOSPC.into()); }
            fs.close(p, fd)?;
        }
'''+s[i:]
open(p,'w').write(s)
PY
C05_WORKER=1 C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_SAMPLE_FILES=1 sh harness/build.sh "$out/seeded"
