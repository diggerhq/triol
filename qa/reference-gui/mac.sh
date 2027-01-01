#!/bin/sh
# E02 on the reference Mac. Run from the repository root inside the macOS VM.
#   qa/reference-gui/mac.sh build   OUT   # compile and ad hoc sign GuiProbe.app and TirolStandin.app
#   (outside the VM) lim macos grant OUT/build/GuiProbe.app accessibility post-events screen-recording
#   qa/reference-gui/mac.sh capture OUT   # run1, run2, skip2 (negative), compare, publish
# Git-safe results land in OUT/publish/<run>/; PNGs stay in OUT/<run>/captures/ for the private store.
set -eu
cd "$(dirname "$0")/../.."
step=$1
out=$2
g="python3 qa/reference-gui/gui.py"
case $step in
build)
  $g host
  $g build --out "$out/build"
  ;;
capture)
  s=qa/reference-gui/scripts/standin.json
  r=qa/reference-gui/scripts/standin-regions.json
  app="$out/build/TirolStandin.app"
  probe="$out/build/GuiProbe.app"
  $g capture $s --app "$app" --probe-app "$probe" --out "$out/run1"
  $g capture $s --app "$app" --probe-app "$probe" --out "$out/run2"
  $g capture $s --app "$app" --probe-app "$probe" --out "$out/skip2" --skip-click 2
  echo "== positive: run1 vs run2 (expect PASS)"
  $g compare "$out/run1" "$out/run2" --regions $r --out "$out/compare-positive.json" || true
  echo "== negative: run1 vs skip2 (expect FAIL at filled)"
  $g compare "$out/run1" "$out/skip2" --regions $r --out "$out/compare-negative.json" || true
  for run in run1 run2 skip2; do $g publish "$out/$run" --out "$out/publish/$run"; done
  cp "$out/compare-positive.json" "$out/compare-negative.json" "$out/build/build.json" "$out/publish/"
  ;;
*) echo "usage: $0 build|capture OUT" >&2; exit 2 ;;
esac
