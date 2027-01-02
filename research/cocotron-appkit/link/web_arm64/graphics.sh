#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Reproduce ten host-side stock inputs from trusted local object trees.
set -euo pipefail
export LC_ALL=C
s=${1:?absolute scratch directory}
out=${2:?fresh absolute output directory}
here=$(cd "$(dirname "$0")" && pwd)
[[ $s = /* && $out = /* ]]
mkdir "$out"
sdk=$s/sdk
lib=$sdk/usr/lib
public=/System/Library/Frameworks
private=/System/Library/PrivateFrameworks
fw=$sdk$public
fd=$fw/Foundation.framework/Versions/C/Foundation
cf=$fw/CoreFoundation.framework/Versions/A/CoreFoundation
objc=$lib/libobjc.A.dylib
system=$lib/libSystem.B.dylib
common=("$fd" "$cf" "$objc" "$system")
icu=$lib/libicucore.A.dylib
base=$s/strict-web
onyx=$s/native/Onyx2D.strict
cg=$out/CoreGraphics
ct=$out/CoreText
io=$out/ImageIO

# The order of the libraries determines the chained import ordinals.
link_framework() {
    local id=$1 compat=$2 current=$3
    shift 3
    ld64.lld -arch arm64 -platform_version macos 11 11 -dylib -fixup_chains \
        -no_uuid -adhoc_codesign -Z -syslibroot "$sdk" -install_name "$id" \
        -compatibility_version "$compat" -current_version "$current" \
        "$@" -o "$out/${id##*/}"
}

link_framework "$public/CoreGraphics.framework/Versions/A/CoreGraphics" 64 1070.22 \
    @"$s/cpu/c05/CoreGraphics.inputs" "$onyx" "${common[@]}" "$s/profiles/ColorSync.strict" \
    "$fw/IOKit.framework/Versions/A/IOKit" "$base/IOSurface"
link_framework "$public/CoreText.framework/Versions/A/CoreText" 1 1 \
    "$s"/fonts/*.o "$cg" "$onyx" "$base/libfreetype.6.dylib" "$base/libharfbuzz.0.dylib" \
    "${common[@]}" "$icu"
link_framework "$public/ApplicationServices.framework/Versions/A/Frameworks/PrintCore.framework/Versions/A/PrintCore" 1 503.8 \
    @"$s/print/PrintCore.inputs" "$cg" "$cf" "$system"
link_framework "$private/CoreSVG.framework/Versions/A/CoreSVG" 1 1 \
    @"$s/svg/CoreSVG.inputs" -dead_strip -exported_symbols_list "$s/svg/api" "$cg" "$cf" "$system"
link_framework "$public/CoreImage.framework/Versions/A/CoreImage" 1 1 \
    @"$s/ciimage/CoreImage.inputs" "$cg" "$fd" "$objc" "$system"

# ImageIO.inputs ends in a diagnostic Onyx2D. Use only the objects and
# export flags, then explicitly supply the verified strict link candidate.
python3 -I - "$s/io/ImageIO.inputs" "$out/ImageIO.objects" <<'PY'
import shlex, sys
from pathlib import Path
src, dst = map(Path, sys.argv[1:])
args = shlex.split(src.read_text())
if len(args) != 17 or Path(args[-1]).name != "Onyx2D" or not all(
    name.endswith(".o") for name in args[3:-1]
):
    raise SystemExit("unexpected ImageIO input list")
dst.write_text(shlex.join(args[:-1]) + "\n")
PY
link_framework "$public/ImageIO.framework/Versions/A/ImageIO" 1 1 \
    @"$out/ImageIO.objects" "$onyx" "$objc" "$fd" "$cf" "$system"
link_framework "$private/CoreUI.framework/Versions/A/CoreUI" 1 608.3 \
    @"$s/catalog/CoreUI.inputs" "$lib/libcompression.dylib" "$cf" "$fd" "$system" "$objc" "$cg" "$io"
link_framework "$private/UIFoundation.framework/Versions/A/UIFoundation" 1 547.5 \
    "$s"/relink/obj/UIFoundation/*.o "$s/nib/Archive.m.o" "$s/flow/NSCollectionViewFlowLayout.m.o" \
    "$s"/fragments/{NSATSTypesetter,NSTextLayoutFragment,NSTextLineFragment}.m.o \
    "$cg" "$ct" "$onyx" "${common[@]}" "$icu" "$out/CoreUI"

ln -s "$onyx" "$out/Onyx2D"
ln -s "$s/cd/CoreData.strict" "$out/CoreData"
python3 -I - "$here/../ui_draw/images.json" "$out" <<'PY'
import hashlib, json, sys
from pathlib import Path
manifest, root = map(Path, sys.argv[1:])
pins = {Path(k).name: v["sha256"] for k, v in json.loads(manifest.read_text()).items()}
for name in ("CoreGraphics", "CoreText", "PrintCore", "CoreSVG", "CoreImage",
             "ImageIO", "CoreUI", "UIFoundation", "Onyx2D", "CoreData"):
    with (root / name).open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != pins[name]:
            raise SystemExit(f"{name} differs from the stock pin")
    print(name, pins[name])
PY
