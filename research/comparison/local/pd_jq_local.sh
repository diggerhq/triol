#!/usr/bin/env bash
# D02: run the D01 jq corpus inside PureDarwin on this Linux host (QEMU TCG, no KVM), without Modal.
# Build: A10-R's research/baselines-rerun/run_local.sh (used as is). Boot + commands: tools/serialdrive.py,
# which proves the shell by evaluating a probe. jq reaches the guest as a second, read-only raw virtio disk
# passed as extra QEMU args (the runner forwards "$@"); the guest reads it by Mach-O magic (tools/pd_cmds.py).
# Usage: pd_jq_local.sh OUTDIR     (build products in $WORK, outside Git)
set -u
ROOT=$(cd "$(dirname "$0")/../../.." && pwd); OUT=$(mkdir -p "$1" && cd "$1" && pwd)
export WORK=${WORK:-${TMPDIR:-/tmp}/d02-pdl}; STORE=${STORE:-$HOME/.local/share/nix/root}
PIN=2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e
JQ=https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-arm64
ts() { date -u +%FT%T.%3NZ; }; step() { echo "== $(ts) STEP $*"; }
mkdir -p "$WORK"
step build; S=$(date +%s)
"$ROOT/research/baselines-rerun/run_local.sh" build > "$OUT/build.log" 2>&1; RC=$?
grep -E "STEP|rc=|^image|^runner|^qemu|\.img$" "$OUT/build.log"; echo "build rc=$RC seconds=$(( $(date +%s) - S ))"
[ $RC = 0 ] || { tail -30 "$OUT/build.log"; exit 20; }
step jq-disk
[ -f "$WORK/jq" ] || curl -fsSL -o "$WORK/jq" "$JQ"
echo "$PIN  $WORK/jq" | sha256sum -c - || { echo "BLOCKED: jq hash is not the pin"; exit 31; }
SIZE=$(stat -c %s "$WORK/jq"); echo size=$SIZE
cp "$WORK/jq" "$WORK/jq.raw" && truncate -s $(( (SIZE + 1048575) / 1048576 * 1048576 )) "$WORK/jq.raw"
python3 "$ROOT/research/comparison/tools/pd_cmds.py" "$ROOT/qa/external/cases/jq-1.8.2-macos-arm64.json" $SIZE > "$OUT/cmds.json"
step boot-and-run
IMG=$(readlink "$WORK/img"); RUN=$(readlink "$WORK/runner"); IMGF=$(cd "$STORE$IMG" && ls *.img | head -1)
rm -rf "$WORK/state"; mkdir -p "$WORK/state"   # cold: fresh AAVMF vars
export PUREDARWIN_IMAGE=$IMG/$IMGF PUREDARWIN_VM_VGA=none PUREDARWIN_VM_DISPLAY=none PUREDARWIN_ARM64_VM_STATE_DIR=$WORK/state
S=$(date +%s)
python3 "$ROOT/research/comparison/tools/serialdrive.py" --script "$OUT/cmds.json" --out "$OUT/serial.log" \
  --boot-timeout "${BOOT_TIMEOUT:-900}" -- \
  unshare -Urm sh -c 'mount --bind "$0/nix/store" /nix/store && r=$1 && shift && exec "$r/bin/puredarwin-arm64-virt" "$@"' \
  "$STORE" "$RUN" -drive "file=$WORK/jq.raw,if=none,id=d02jq,format=raw,readonly=on" -device virtio-blk-pci,drive=d02jq \
  > "$OUT/result.json"
echo "serialdrive rc=$? seconds=$(( $(date +%s) - S ))"
python3 -c "import json,sys;r=json.load(open(sys.argv[1]));print('boot',r['boot']);[print(c['id'],c['status'],c['rc']) for c in r['commands']]" "$OUT/result.json"
step done
