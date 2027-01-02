# ARM64 text markers for WebCore

Isolated compatibility experiment. WebCore stays on the host. The standalone
client uses a separate install name so it never replaces ApplicationServices.
This does not supply an accessibility server or the client and thread APIs.

Use [Darling 2e20fd3d](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/ApplicationServices/HIServices)
(GPL-3.0-or-later), its configured header SDK, LLVM 21.1.8 and the
[stock replay inputs](../ui_draw/README.md). DARLING is the checkout root.
SDK is the strict ARM64 library sysroot containing CoreFoundation and libSystem.
Use an empty, initially nonexistent OUT outside the repository.
From research/cocotron-appkit run

```sh
AX="$PWD/link/ax_marker"
sh "$AX/build.sh" "$DARLING" "$SDK" "$OUT"
python3 -IB "$AX/replay.py" "$RUNTIME" "$LAYOUT" "$TSTART" "$KERNEL" "$OUT"
```

The build verifies source hashes before selecting lines 1–146 of
HIServices/src/AXTextMarker.c, including its license. This ends before the
unrelated client and secondary-thread policy. Keep extracted source and
binaries local. The export list and missing symbols when omitting the provider
must each equal the eight WebCore names. The client checks embedded zeros,
copied bytes, type IDs, equality, hashes, reversed ranges, invalid inputs,
and retained endpoints after releasing the original markers and range.

Both layouts passed with 2,236 pages each, one markers passed line and exit 37
using the stock signed lookup from the layout and the #777 combined tree
a9ad6365 kernel and tstart. Provider SHA-256 starts f3cdbb8d and client
357d107a. These results cover the measured inputs only. The upstream
length addition has no overflow guard for extreme positive lengths.

## Optional host-only link comparison

Use the expanded WebCore clang++ link arguments from the ARM64 build in its
build directory, without shell wrappers. Preserve all 1,113 WebCore and PAL
objects. For this diagnostic omit only absent framework pairs for Accelerate,
AudioToolbox, AudioUnit, AVFoundation, Cocoa, CoreAudio, CoreMedia,
NetworkExtension, OpenGL, Quartz, SceneKit, VideoToolbox, Network and
DataDetectorsCore. Replace the unmatched `-sub_library libobjc` with
`-Wl,-reexport_library,$SDK/usr/lib/libobjc.A.dylib` and supply the existing
providers directly. With the adjusted compiler and arguments in the Bash
array LINK and the standalone CoreVideo provider at CV, run

```sh
python3 -I "$AX/delta.py" "$OUT" "${LINK[@]}" \
  -framework AppKit -framework CoreGraphics -framework CoreText \
  -framework ImageIO -framework ApplicationServices "$CV"
```

Both links must fail strictly on unresolved names. The script redirects
outputs to OUT and records logs and symbol lists. Measured 149 before and
141 after, with only the eight expected symbols removed. This checks symbol
coverage only. A complete WebCore link and integration into the umbrella
remain open.
