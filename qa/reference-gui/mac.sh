#!/bin/sh
# E02 on the reference Mac. Run from the repository root inside the macOS VM.
#   qa/reference-gui/mac.sh build   OUT   # compile and ad hoc sign GuiProbe.app and TirolStandin.app
#   (outside the VM) lim macos grant OUT/build/GuiProbe.app accessibility post-events screen-recording
#   qa/reference-gui/mac.sh capture OUT   # run1, run2, skip2 (negative), compare, publish
# Each failed run leaves diagnosis.json (who has keyboard focus, the app's AX tree).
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
  cap="$g capture $s --app $out/build/TirolStandin.app --probe-app $out/build/GuiProbe.app"
  # Pick the text mode: unicode payloads first, ANSI key codes if those do not reach the field.
  mode=
  for m in unicode keys; do
    echo "== try text mode $m"
    if $cap --text-mode $m --out "$out/try-$m"; then mode=$m; break; fi
    cat "$out/try-$m/diagnosis.json" 2>/dev/null | head -c 4000; echo
  done
  if [ -n "$mode" ]; then
    echo "== text mode: $mode"
    $cap --text-mode $mode --out "$out/run1" || true
    $cap --text-mode $mode --out "$out/run2" || true
    $cap --text-mode $mode --out "$out/skip2" --skip-click 2 || true
    echo "== positive: run1 vs run2 (expect PASS)"
    $g compare "$out/run1" "$out/run2" --regions $r --out "$out/compare-positive.json" || true
    echo "== negative: run1 vs skip2 (expect FAIL at filled)"
    $g compare "$out/run1" "$out/skip2" --regions $r --out "$out/compare-negative.json" || true
  fi
  mkdir -p "$out/publish"
  for run in try-unicode try-keys run1 run2 skip2; do
    [ -f "$out/$run/record.json" ] && $g publish "$out/$run" --out "$out/publish/$run"
  done
  cp "$out"/compare-*.json "$out/build/build.json" "$out/publish/" 2>/dev/null || true
  ls "$out/publish"
  ;;
*) echo "usage: $0 build|capture OUT" >&2; exit 2 ;;
esac
