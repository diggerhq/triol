# DataDetectorsCore for explicit web URLs

An opt-in, original Apache-2.0 implementation of the six C calls in the
macOS hit-test path. No WebKit feature flags change. No other detector
framework or action UI is provided.

## Caller and scope

Interface and call-site observations from Darling WebKit
[30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source)
under the licenses in those files. No source copied.

- WebCore/PAL/pal/spi/{cocoa/DataDetectorsCoreSPI.h,mac/DataDetectorsSPI.h}
  supply the signatures and options. WebCore/editing/cocoa/DataDetection.mm
  lines 85–133 scan the whole string, request nonoverlapping hits, check
  the CF type, then compare a hit position to half-open UTF-16 ranges.
  The temporary string can die before scanning. A selected result is
  bridged into an Objective-C array for an action context.
- Lines 135–177 first check availability of **DataDetectors**, a separate
  framework. The scanner alone cannot make that check pass. Objective-C
  bridging, action contexts and the iOS fragment API remain unverified or
  unsupported. The private query representation here is opaque and only
  works with the six functions in this directory.
- WebKit/WebProcess/Plugins/PDF/UnifiedPDF/UnifiedPDFPlugin.mm:417
  enables PDF document detection. PDFDataDetectorOverlayController.mm:228
  asks the page for scanner results. PDFDataDetectorItem.mm:43–67 uses
  actions and past-date checks. These separate PDFKit and soft-linked
  interfaces are outside the six direct imports.

Only standard scanner type 0, flags 0 and whole-string queries are accepted.
A scanner belongs to one caller at a time. A query owns an immutable text
snapshot. A scan builds a fresh CF array with retained, typed results.
Copies for options 0 and 1 survive rescanning and scanner release. A failed
scan clears prior results. Unsupported modes fail. No CFError is constructed.
The result type is registered with the runtime, following the interface in
[Darling CoreFoundation d11dc471](https://github.com/darlinghq/darling-corefoundation/blob/d11dc471e5d6b1e30db5a1a64cc6b3b0663d27ba/include/CoreFoundation/CFRuntime.h).

Detection is deliberately narrow. Explicit HTTP(S) tokens up to 2048 UTF-16
units with dotted ASCII names and alphabetic final labels can match. The
path, query and fragment accept a small ASCII subset and percent escapes.
Spaces, controls, angle brackets, parentheses, quotes and selected Unicode
separators delimit tokens. One trailing period, comma or exclamation mark
is treated as prose. This can miss valid links or trim real punctuation.
There is no URL validation for navigation, network access, IDNA conversion,
port or user-info parsing, phone, date, address or email detection.

## Reproduce

With Clang and Linux Swift CoreFoundation, set SWIFT to the absolute
lib/swift directory. Run from here.

```sh
./check.sh
CFLAGS="-fsanitize=address,undefined" ./check.sh
```

For a configured Darling header tree, LLVM and a strict runtime SDK use
absolute paths and an absent output directory.

```sh
headers="$DARLING/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
./cross.sh "$headers" "$SDK" "$OUT"
```

Pass - for SDK to compare object names only. Full mode requires real
CoreFoundation and libSystem, including the CF runtime registration and
creation functions. It links DataDetectorsCore and a client, then requires
omitting the provider to miss exactly exports.txt. Use only the resulting
DataDetectorsCore as a direct additional input to a separate strict link.

Linux Swift 6.4.2 and Clang 21.1.8 passed the host checks including ASan
and UBSan. The ARM64 object comparison passed with Darling's pinned
CFRuntime.h, Swift CoreFoundation headers in non-Swift deployment mode
and Zig 0.17.1 Darwin libc headers. No strict SDK link, WebCore delta,
guest execution, user-visible hit test or PDF behavior established here.
