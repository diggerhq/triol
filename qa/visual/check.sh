#!/bin/sh
# Host-only check for qa/visual (E03). Run from the repository root. Python 3 standard library only.
set -eu
python3 -m unittest -v qa.visual.test_visual
python3 -m qa.visual.selftest
python3 -m qa.visual.inputscript check qa/visual/vectors/demo-script.json
# end to end: one script, two runners that differ only in anti-aliasing, graded
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -m qa.visual.inputscript replay qa/visual/vectors/demo-script.json --fake-demo --aa grid4 --out "$tmp/a"
python3 -m qa.visual.inputscript replay qa/visual/vectors/demo-script.json --fake-demo --aa rooks8 --out "$tmp/b"
python3 -m qa.visual.inputscript grade "$tmp/a" "$tmp/b" --regions qa/visual/vectors/demo-regions.json
