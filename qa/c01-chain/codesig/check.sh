#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rev=$(git rev-parse HEAD)
echo "source $rev"
git -C ../../.. archive "$rev" runtime/start/tools/round_linkedit.py runtime/{plan,linker}/{Cargo.toml,src} kernel/{memory,codesign}/{Cargo.toml,src} | tar -x -C "$work"
cd "$work"
mkdir -p qa/c01-chain/codesig
cp "$here"/{Cargo.toml,Cargo.lock,probe.rs} qa/c01-chain/codesig/
python3 "$here/fixtures.py"
build() {
    cargo build --quiet --offline --locked --manifest-path qa/c01-chain/codesig/Cargo.toml --target-dir target
}
build
target/debug/probe unsigned
target/debug/probe signed

# Mutate only the disposable copy. Run the same signed oracle against it.
python3 - <<'PY'
from pathlib import Path
path = Path("runtime/linker/src/lib.rs")
src = path.read_text()
anchor = "    let (imgs, sources) = validate("
if src.count(anchor) != 1:
    raise SystemExit("expected one loader validation site")
path.write_text(src.replace(anchor, """
    let text = plan.images[0].segments.iter().find(|s| s.name == "__TEXT").unwrap();
    space.map_zeroed(frames, mem, hw, text.va, text.vmsize, Perm::RX, Perm::RX).unwrap();
""" + anchor))
PY
build
echo "mutant: map __TEXT before validation"
status=0
target/debug/probe signed > mutant.log || status=$?
cat mutant.log
test "$status" = 1
for slide in 0x100000000 0x80000c000; do
    grep -Eq "^v=0 signed=true slide=$slide pages=[1-9][0-9]* maps=[1-9][0-9]* UnsupportedCommand image=/bin/pair cmd=0x1d$" mutant.log
done
echo "PASS: early __TEXT mapping rejected at both slides"
