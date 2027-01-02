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
