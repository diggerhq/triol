#!/bin/bash
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
d=$1
repo=$2
w=$3
mkdir "$w"
[ "$(git -C "$d" rev-parse HEAD)" = 2e20fd3dfb6c93ffa52a38288c779be77bd256a0 ]
HI=$d/src/frameworks/Carbon/HIToolbox
sdk=$d/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk
cc=(clang -target arm64-apple-macos11 -nostdinc -fblocks -isystem "$(clang -print-resource-dir)/include" -isystem "$sdk/usr/include" -isystem "$d/src/include" -isystem "$d/framework-include" -isystem "$d/framework-private-include" -I "$HI/include" -O2)
"${cc[@]}" -fno-stack-protector -ffreestanding -c "$root/queue.c" -o "$w/queue.o"
llvm-nm -ugj "$w/queue.o" |LC_ALL=C sort -u > "$w/needs"
[ "$(wc -l < "$w/needs")" = 13 ]
# Only declarations from the pinned QD header for the unused classic drawing helper.
echo '#include <QD/QD.h>' >"$w/qd.h"
grep -E '^void (SetPort|SetGDevice)\(' "$d/src/frameworks/ApplicationServices/QD/include/QD/QD.h" >>"$w/qd.h"
for unit in Loop Queue Targets; do
  "${cc[@]}" -flto -DDARLING -iquote "$d/src/frameworks/CoreServices/src/CarbonCore" -include "$w/qd.h" -c "$HI/src/CarbonEvent$unit.c" -o "$w/$unit.o"
done
common=(ld64.lld -arch arm64 -platform_version macos 11 11 -fixup_chains -no_uuid -adhoc_codesign)
"${common[@]}" -dylib -install_name /System/Library/Frameworks/Carbon.framework/Versions/A/Frameworks/HIToolbox.framework/Versions/A/HIToolbox \
   -current_version 994.6 -compatibility_version 1 "$w"/{Loop,Queue,Targets}.o -dead_strip -exported_symbols_list "$w/needs" -undefined dynamic_lookup -o "$w/HIToolbox"
"${common[@]}" -pagezero_size 0x4000 "$w/queue.o" "$w/HIToolbox" -o "$w/queue"
sha256sum "$w/queue" "$w/HIToolbox"
cd "$repo"
rustc --edition 2021 --crate-name tirol_codesign --crate-type rlib "$repo/kernel/codesign/src/lib.rs" -o "$w/libtirol_codesign.rlib"
rustc --edition 2021 "$root/check.rs" --extern tirol_codesign="$w/libtirol_codesign.rlib" -o "$w/check"
"$w/check" "$w/queue"
cd research/cocotron-appkit
python3 -EB - "$w" <<'PY'
from link.check import *
w=Path(sys.argv[1])
n=set((w/"needs").read_text().splitlines())
a=(w/"queue").read_bytes()
dep,=probe.macho.read(a)["dylibs"]
from link.hitoolbox import HI
probe.require_equal("dependency", (dep["kind"], dep["name"]), ("load", HI))
probe.require_equal("client", sorted(probe.chained(a)), sorted((s, 1, False) for s in n))
_,e,i=inspect(w/"HIToolbox",dep['name'])
probe.require_equal("exports", e, n)
probe.require_equal("queue imports", digest(w/"HIToolbox.flat"),
                    "745117ceb04fd00cae9f44ed8842cb28871d0a0190404624c5df2d8d9d027fdf")
probe.require_equal("queue bindings", sorted(i), sorted((s,-2,False) for s in (w/"HIToolbox.flat").read_text().splitlines()))
print("13/13 strong binds confirmed")
PY
