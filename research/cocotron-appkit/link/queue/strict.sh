#!/bin/bash
# Usage: bash strict.sh W TRIOL_CHECKOUT I02_SYSROOT
# W is a completed lto.sh run directory. All arguments are absolute.
set -euo pipefail
w=$1
repo=$2
sdk=$3
cf=/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation
sys=/usr/lib/libSystem.B.dylib
hi=/System/Library/Frameworks/Carbon.framework/Versions/A/Frameworks/HIToolbox.framework/Versions/A/HIToolbox
common=(ld64.lld -arch arm64 -platform_version macos 11 11 -fixup_chains -no_uuid -adhoc_codesign)
mkdir "$w/strict"
"${common[@]}" -dylib -install_name "$hi" -current_version 994.6 -compatibility_version 1 \
  "$w"/{Loop,Queue,Targets}.o -dead_strip -exported_symbols_list "$w/needs" \
  -Z -syslibroot "$sdk" "$sdk$cf" "$sdk$sys" -o "$w/strict/HIToolbox"
"${common[@]}" -pagezero_size 0x4000 "$w/queue.o" "$w/strict/HIToolbox" -o "$w/strict/queue"
cmp "$w/queue" "$w/strict/queue"
"$w/check" "$w/strict/queue"
cd "$repo/research/cocotron-appkit"
python3 -EB - "$w" "$hi" <<'PY'
from link.strict import *
w,install=Path(sys.argv[1]),sys.argv[2]
names=set((w/"needs").read_text().splitlines())
bound=verify(w/"strict/HIToolbox",install,{CF:12,SYSTEM:14},names)
requests=(w/"HIToolbox.flat").read_text().splitlines()
probe.require_equal("strict bindings",sorted(bound),sorted((n,1 if n.startswith(("_CF","_kCF")) else 2,False) for n in requests))
PY
