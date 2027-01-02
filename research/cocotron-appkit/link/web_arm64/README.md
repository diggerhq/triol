# ARM64 LibXslt and JavaScriptCore

Run from this directory on Linux. The two stages have separate link roots.
Only the standalone LibXslt transform uses QEMU here. The WebKit slice
is a cross-build for host inspection. It does not install a framework.

## Inputs

Use the [stock runtime and layout](../ui_draw/README.md) and a signed
large-store tstart with the C05 display kernel. The replay used the
stock #723 tstart and #757 kernel with worker, display, display input
and sample files enabled. PATH needs unwrapped Clang and LLVM 21.1.8
including ld64.lld, Python 3.12 and qemu-system-aarch64. For WebKit
also provide a Linux compiler with host headers in CC_FOR_BUILD,
CMake 4.5, Ninja, Flex 2.6.4, Bison 3.8.2, Ruby, Perl, gperf and unifdef.

DARLING is the populated #681 Darling source checkout at
2e20fd3dfb6c93ffa52a38288c779be77bd256a0 with Developer, basic-headers,
src/include, libcxx bdf7aa12, libcxxabi 8c786fca and XNU 45136fd1.
Use scratch paths without spaces. OUT must be absent. Supply three local
GitHub codeload archives from https://codeload.github.com/darlinghq/REPO/tar.gz/COMMIT.
The scripts verify the gitlinks and archive SHA-256 before extraction.

- XSLT uses darling-libxslt 09ce226d115ccd28b78683496cd6309fc722c369
- BOOTSTRAP uses darling-bootstrap_cmds 8a7a7a7d5eed5ef304e0ac2b8ce8766456b3f162
- WEBKIT uses darling-webkit 30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1

## Signed transform

```sh
python3 -IB transform.py "$DARLING" "$RUNTIME" "$LAYOUT" "$XSLT" "$OUT" "$TSTART" "$KERNEL"
```

Build all 19 xslt_SRCS with the pregenerated headers. Normalize source
paths in diagnostics for a stable provider hash. The linker-signed
library depends on libSystem and libxml2. Removing it must leave exactly
the four strong XSLT imports unresolved. The client disables network
parsing and applies one stylesheet to two in-memory documents. Both
slides printed A|C| then B| and exited 37 with 87 EL0 traps. This tests
selection and ordering on fixed data only.

## Host cross-build

PATHS is the [closure JSON path map](../cf_overlay/README.md#host-only-closure).
Only Carbon, CoreServices, ApplicationServices and Metal are taken from
it, with digest and install-name checks. Three parent frameworks otherwise
resolve to nested images. The toolchain uses Darling's Mac slice template,
the SDK for headers and the separate libs directory for linked images.
It targets macOS 14 with SDK version 27 in the link command. The linker
warns that libdyld targets 26.4. Deployment compatibility is untested.

```sh
export CC_FOR_BUILD=/absolute/path/to/host/clang
python3 -IB engine.py "$DARLING" "$RUNTIME" "$LAYOUT" "$OUT" "$PATHS" "$BOOTSTRAP" "$WEBKIT"
ninja -C "$OUT/arm64" -j12 JavaScriptCore
python3 -IB verify.py "$OUT/arm64"
```

This configures WebCore and WebKit directly, avoiding the full Darling
superbuild's other unpopulated submodules. Host migcom preprocesses the
target definitions via build-mig. All four generated Mach exception
files must match. Executable dead stripping removes unused WTF code
from the LLInt extractors. Frameworks retain strict undefined checks.
JavaScriptCore alone links the hidden XNU policy wrapper and Metadata.
The checker relinks without both and requires exactly five missing names.
It verifies the Mach-O flags, API exports, hidden wrappers and provider
bindings. The ARM64 framework passed, including the two libSystem
imports for the wrapper. This is link evidence only. The standalone
loader rejected the full export trie at its 32,768-node limit.

WebCore compilation needs the SDK's missing dns_sd.h from
darling-mDNSResponder a318ce5d4cd0611c2a8d9c7a6c9ca4b9fa38ac19,
mDNSShared/dns_sd.h. The next dangling SDK link is nw/conn_lib.h.
Use mptcp_client/conn_lib.h from darling-network_cmds
9a0a90e2021ecdde91986b91f65a236eda158023. Both previously failing
network sources compiled with these two local headers.

```sh
echo "34ea18530a898913651facd162e96dfd50408f795b14a2f811777cf83b97e6ea  $DNS_HEADER" | sha256sum -c -
echo "b412b46311d78c8fc10bc27d8bdaeacbc45b1b10b84584aa446498ef0ab0339e  $CONN_HEADER" | sha256sum -c -
mkdir -p "$OUT/zlib/nw"
cp "$CONN_HEADER" "$OUT/zlib/nw/conn_lib.h"
cp "$DNS_HEADER" "$OUT/zlib/dns_sd.h"
ninja -C "$OUT/arm64" -j8 WebCore
```

The narrow include directory keeps SDK C headers behind libc++ wrappers.
Later links still lack frameworks including Accelerate, AudioToolbox
and AVFoundation. No claim of WebCore, WebKit, XPC service execution,
HTML rendering or Ghostty launch.

## Recover lost input paths

From the repository root with unwrapped LLVM 21.1.8, Python 3.12 and a
host C compiler, rebuild two exact inputs. The interpreter predates the
dlerror change. Use the lookup variant unchanged. The kernel library is
the reply variant, even though the script also builds a sleep variant.

```sh
work=$(mktemp -d)
link=research/cocotron-appkit/link
git archive 87736d1b75831b4ea380a804fefdd16e260331bd \
  runtime/start/guest runtime/start/tools runtime/tlv/guest \
  runtime/objc/port/include | tar -xC "$work"
sh "$work/runtime/start/guest/build.sh" "$work"
bash "$link/l04.sh" "$work/l04"
sha256sum "$work/dyld-lookup" "$work/l04/obj/reply.dylib"
```

The hashes start with 725a9f01 and fec2d787. For an inventory with just
these two inputs, supply only "$work" as a search root below. Otherwise
include the real build directories for the #681 keyboard run, #684 Swift
runtime and the four parent frameworks. Use a fresh output each time.

```sh
inputs="$work/inputs"
python3 -IB "$link/web_arm64/recover.py" "$inputs" "$work" \
  "$KEYBOARD_BUILD" "$SWIFT_BUILD" "$PARENT_BUILD"
```

This searches local thin ARM64 images by SHA-256, including renamed files.
It skips Git metadata and does not descend through directory symlinks.
Keep the original builds in place. Inspect inventory.json for missing
install names and full hashes. A partial set exits 1. With all 105 stock
matches, the script writes a path-only layout for draw.inputs and links
Swift Core where that reader expects it. This is sufficient for the runtime
arguments below only. The layout is not a tstart invocation. All four
additional parents must match for paths.json and exit 0.

```sh
RUNTIME="$inputs/runtime"
LAYOUT="$inputs/layout.json"
PATHS="$inputs/paths.json"
python3 -IB "$link/web_arm64/test_recover.py"
```

If no build survives, start with
`I02_MACH_DEADLINES=1 JOBS=14 bash research/darling-userland/run.sh "$work/i02"`.
Inspect logs/build.log and logs/ninja.log even if the wrapper exits zero.
The [I02 table](../../../darling-userland/TABLE.md) covers
only part of the set by install name. A name match cannot establish a
byte match. The [strict keyboard replay](../first_window.md#serial-keyboard-dispatch-probe)
also needs the local strict AppKit object list and providers described
in [ui_draw](../ui_draw/README.md). Build Swift Core with
`runtime/swift/tools/concurrency.sh "$CACHE" "$GUEST" "$SWIFT_BUILD"`
after staging the signed guest providers. These steps depend on external
build inputs. A complete clean rebuild has not been verified.

### Partial rebuild from an empty cache

With the native deadline option above, I02 produced 885 ARM64 images.
Only hdiutil failed to link (missing DiskArbitration). The stock scan
matched 52/105 including the two Tirol inputs above. The steps below
raised this to 61/105 and 0/4 parents. Re-signing other I02 libraries
with ldid 2.1.5 did not recover additional pins. Keep the build intact.

Set `i02` to the absolute I02 output directory and `scratch` to a fresh
absolute path without spaces. Use Bash from research/cocotron-appkit.
Stage the first ARM64 dylib for each install name in the local I02
inventory. This directory is for linking only. Individual providers
can differ from the guest pins even when the resulting client matches.

```sh
set -eu
sdk="$scratch/sdk"
python3 -I - "$i02" "$sdk" <<'PY'
import json, sys
from pathlib import Path
root, sdk = map(Path, sys.argv[1:])
sdk.mkdir(parents=True)
for row in json.loads((root / "inventory.json").read_text())["images"]:
    image = row["slices"][0]
    key = image["id"]
    if image["arch"] != "arm64" or image["type"] != "dylib" or not key:
        continue
    if not key.startswith(("/usr/lib/", "/System/Library/")) or ".." in Path(key).parts:
        continue
    dest = sdk / key[1:]
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.symlink_to(root / "build" / row["path"])
PY
```

Use the documented directory names under `$scratch` in the following order.

1. Run the [AppKit baseline](../README.md), [DiskArbitration](../disk.md),
   [graphics](../graphics.md), [fonts](../fonts.md) and [Onyx2D](../onyx.md).
2. Append `--sdk "$sdk"` to the Python commands for [GIF](../gif.md),
   [JPEG](../jpeg.md), [TIFF](../tiff.md) and [PNG](../jpeg.md#combine-with-png-and-zlib).
   For [ColorSync](../profiles.md) use both `--graphics "$scratch/graphics"`
   and `--sdk "$sdk"` on the first run. Only the five-export variant matched.
3. Run [font engines](../engines.md) then [Fontconfig](../fontconfig.md).
   Keep the objects and export lists. Do not use the diagnostic dylibs as
   runtime providers.

Run these four strict links. The FreeType objects are sorted by filename.
Fontconfig follows Meson source order with fcpat.c appended. HarfBuzz
needs only libSystem for this export list.

```sh
export LC_ALL=C
out="$scratch/strict-web"
mkdir "$out"
lib="$sdk/usr/lib"
cf="$sdk/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
da=/System/Library/Frameworks/DiskArbitration.framework/Versions/A/DiskArbitration
strict_link() {
    local id=$1 version=$2
    shift 2
    ld64.lld -arch arm64 -platform_version macos 11 11 -dylib -fixup_chains \
      -no_uuid -adhoc_codesign -Z -syslibroot "$sdk" -install_name "$id" \
      -compatibility_version "$version" -current_version "${current:-$version}" \
      "$@" "$lib/libSystem.B.dylib" -o "$out/${id##*/}"
}
strict_link "$da" 1 @"$scratch/disk/DiskArbitration.inputs" "$cf"
strict_link /usr/lib/libfreetype.6.dylib 1 "$scratch"/engines/*.c.o
strict_link /usr/lib/libharfbuzz.0.dylib 1 -exported_symbols_list \
  "$scratch/engines/shaping.txt" "$scratch/engines/harfbuzz.o"
fc="$scratch/fc"
sed -n "s/^  '\\([[:alnum:]_]*\\.c\\)',.*/\\1.o/p" \
  "$fc/fontconfig-2.18.4/src/meson.build" > "$out/fc-order"
mapfile -t units < "$out/fc-order"
test "${#units[@]}" -eq 29
strict_link /usr/lib/libfontconfig.1.dylib 18 -exported_symbols_list \
  "$fc/fontconfig.txt" "${units[@]/#/$fc/}" "$fc/fcpat.c.o" \
  "$out/libfreetype.6.dylib" "$lib/libexpat.1.dylib" "$lib/libiconv.2.dylib"
python3 -IB link/web_arm64/recover.py "$scratch/inventory" "$work" "$i02/build" \
  "$out" "$scratch"/{gif-out,jpeg-out,tiff-out,codecs,profiles}
```

Expect exit 1 for the incomplete inventory. Check the full digests via
inventory.json. No guest boot or WebCore link is established by this scan.

### Four more strict matches

Continue in the same Bash shell with the same SDK. Run
[appkit.py](../appkit.md) to populate relink/obj. Initialize the
`fmdb`, `sqlite` and `libtrace` submodules under
`$scratch/src/darling/src/external` at their gitlinks. Run the
[icons.py --fmdb](../icons.md) and [UTType](../uttype.md) recipes.
For [surface.py](../surface.md), use the **87736d1b** checkout and
`$scratch/surface681` as the output directory. The later #699 variant
matches the overlay manifest instead of the stock one. The Ghostty
slice used by appkit.py and surface.py must pass the existing digest check.

```sh
fw="$sdk/System/Library/Frameworks"
fd="$fw/Foundation.framework/Versions/C/Foundation"
objc="$lib/libobjc.A.dylib"
lslib="$fw/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/LaunchServices"
private=/System/Library/PrivateFrameworks
public=/System/Library/Frameworks
strict_link "$private/CollectionViewCore.framework/Versions/A/CollectionViewCore" 1 \
  "$scratch"/relink/obj/CollectionViewCore/*.o "$fd" "$cf" "$objc"
strict_link "$private/FMDB.framework/Versions/A/FMDB" 1 \
  @"$scratch/db/FMDB.inputs" "$lib/libsqlite3.0.dylib" "$fd" "$objc"
current=709 strict_link "$public/UniformTypeIdentifiers.framework/Versions/A/UniformTypeIdentifiers" 1 \
  @"$scratch/ut/UniformTypeIdentifiers.inputs" "$lslib" "$fd" "$cf" "$objc"
strict_link "$public/IOSurface.framework/Versions/A/IOSurface" 1 \
  "$scratch"/surface681/{api,constants,surface}.m.o -dead_strip \
  -exported_symbols_list "$scratch/surface681/IOSurface.api" "$fd" "$cf" "$objc"
python3 -IB link/web_arm64/recover.py "$scratch/inventory65" "$work" "$i02/build" \
  "$out" "$scratch"/{gif-out,jpeg-out,tiff-out,codecs,profiles}
```

The scan matched 65/105 stock and 0/4 parents. The expected exit remains 1.

### Replay ten graphics and data providers

Continue from the 65-image build. Keep the same absolute scratch paths
and the strict links in `$scratch/strict-web`. Use the following recipes
to prepare the remaining input directories under `$scratch`.

- Run [native_paths.py](../native_paths.md) with `--strict` into `native`.
  Use the four strict codecs in the documented order, FreeType and
  Fontconfig from strict-web, and profiles/ColorSync.strict.
- Run [cpu_graphics.py](../graphics.md) with `--c05` into `cpu`.
  Run [appkit.py](../appkit.md#optional-imageio-relink) with `--imageio`
  into `io`, keeping the original `relink` directory intact.
- Run [printcore](../printcore.md), [svg](../svg.md), [ciimage](../ciimage.md)
  and [catalog](../catalog.md) into `print`, `svg`, `ciimage` and `catalog`.
- Run [nib](../nib.md), [flow](../flow.md) and [fragments](../fragments.md)
  into `nib`, `flow` and `fragments`. Run [coredata](../coredata.md)
  with `--sdk "$sdk"` into `cd`.

The helper uses the stock library order, including the ImageIO and
CoreUI baselines from #780 and #781. It replaces the diagnostic Onyx2D
path in the ImageIO response file and checks all ten full hashes.

```sh
bash link/web_arm64/graphics.sh "$scratch" "$scratch/graphics-strict"
python3 -IB link/web_arm64/recover.py "$scratch/inventory75" "$work" "$i02/build" \
  "$scratch"/{strict-web,gif-out,jpeg-out,tiff-out,codecs,profiles,graphics-strict}
```

The fresh link replay matched 75/105 stock images and 0/4 parents.
The scan still exits 1. LLD warns about libdyld targeting 26.4 with an
11.0 deployment target. Matching bytes does not establish guest execution.
