#!/usr/bin/env bash
# A10-R series: emulator-only startup then boot, for cold1 warm1 cold2 warm2; classify each with A10's
# classifier via tools/classify.py (LF framing) and, for the record, with A10's phases.py CLI as is.
set -u
HERE=$(cd "$(dirname "$0")" && pwd); WORK=${WORK:-${TMPDIR:-/tmp}/pdr}; EV=$HERE/evidence; mkdir -p "$EV"
PROF=$HERE/profiles/puredarwin-arm64-virt-minimal-r.json; SYS=puredarwin-d475298d49e98a2bcded2588d2fbe5bfbfacdb0a
rm -rf "$WORK/state-c1" "$WORK/state-c2" "$WORK/state-startup"
for spec in cold1:c1 warm1:c1 cold2:c2 warm2:c2; do
  name=${spec%:*}; st=$WORK/state-${spec#*:}
  "$HERE/run_local.sh" startup "$WORK/state-startup" > "$EV/startup-$name.json"
  "$HERE/run_local.sh" boot "$name" "$st"
  cp "$WORK/boot-$name.log" "$EV/boot-$name.log"
  E=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("emulator_startup_s",""))' "$EV/startup-$name.json")
  python3 "$HERE/tools/classify.py" "$PROF" "$EV/boot-$name.log" --system $SYS --host-isa x86_64 --target-isa arm64 \
    --accel tcg ${E:+--emulator-startup-s $E} > "$EV/phases-$name.json"
  python3 "$HERE/../baselines/tools/phases.py" "$PROF" "$EV/boot-$name.log" --system $SYS --host-isa x86_64 \
    --target-isa arm64 --accel tcg > "$EV/phases-a10cli-$name.json"
  echo "$name status=$(grep -o '"status": "[a-z]*"' "$EV/phases-$name.json") a10cli=$(grep -o '"status": "[a-z]*"' "$EV/phases-a10cli-$name.json")"
done
(cd "$EV" && sha256sum boot-*.log > SHA256SUMS)
