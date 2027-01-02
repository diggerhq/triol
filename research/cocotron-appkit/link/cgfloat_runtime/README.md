# Swift CGFloat runtime for ARM64 hosting

The independent label client links to SwiftUI. The tested SwiftUI image
has exactly one direct import from libswiftCoreGraphics at ordinal 4,
the nominal descriptor for CGFloat. This recipe builds a numeric provider
for that dependency. It does not install or replace any SDK file.

The original ui_font slice traps on an available SignedNumeric initializer.
Linking Host.swift and Exact.swift against that Linux module reproduced
a fatal error at CGFloat.swift line 153 on the first conversion, even for
zero. The hosting client itself did not trigger that trap.

Use the same pinned swift-corelibs-foundation source (bec43f65, Apache 2.0
with Swift Runtime Library Exception) under the Darling tree. The recipe
checks the source digest before extracting the frozen numeric type through
Strideable and the vararg and Codable conformances. It delegates exact
integer conversion to NativeType, returning nil on rounding, and checks
Sendable at compile time. The original ui_font recipe is unchanged.

## Reproduction

From research/cocotron-appkit use the ui_draw signed layout manifest,
stock tstart and stock display kernel, the L15 Swift cache and isolated
runtime, Darling source root and strict SDK. Use a fresh output directory.
The host needs Swift 6, ld64.lld, LLVM tools and qemu-system-aarch64.

```sh
python3 -IB link/cgfloat_runtime/check.py \
  "$CACHE" "$RUNTIME" "$SRC" "$SDK" "$LAYOUT" "$TSTART" "$KERNEL" "$scratch/numeric"
```

The strict linker emits 160 exports and 195 strong bindings, 193 to
SwiftCore and two to libSystem. The signed client requires the descriptor
and generic exact initializer. Omitting the provider must fail on both.
The Linux client and both guest layouts test the rounding boundary at
2^53 and signed and unsigned extremes. The guest also checks nominal
identity through array casts, negative zero, NaN and real CGRectInset and
CGRectGetMaxX calls. C assertions and Swift IR check eight-byte scalar
layout, double passing and a four-double rectangle. Both signed layouts
printed `CGFloat passed` and exited zero with 124 EL0 traps each.

For the [host-only label preflight](../ui_image/README.md#generic-label-preflight-on-the-host)
replace only FONT_OUTPUT in the preflight command with "$scratch/numeric".
The original framework remains unchanged. Both layouts passed with 109
images, 48 initializers, 301,763 fixups, zero unresolved weak imports and
8,649 pages including 4,242 store pages (69,496,840 bytes). The default
8,192-frame control still fails mapping the store.

## Numeric-only scope

Only the standalone geometry client and provider were added to the signed
guest layouts. The diagnostic SwiftUI image still lacks 192 of 654 strong
Ghostty imports. Its generic hosting behavior and graph ABI remain
unverified in the guest. Ghostty also imports seven strong symbols directly
from overlay ordinal 47 outside this numeric scope. These are CGColor.clear,
CGContext.draw(_:in:byTiling:), Encodable and Decodable conformances for
CGRect and CGSize, and Equatable for CGSize. No application was launched.

## Direct overlay imports

Append "$THIN" (the pinned Ghostty ARM64 slice) to the check.py command
above, using a fresh output directory. Only the host reads this slice.
This selects the extended provider and standalone client. Both the
provider exports and the client's strong bindings cover all seven names
from ordinal 47. Omitting the provider fails the link on every name.
The provider exports 173 names and binds 201 SwiftCore symbols, two
libSystem functions and three functions from the signed C framework.

On Linux the same geometry extensions use the SDK's CFCGTypes.h and
Swift Foundation JSONEncoder and JSONDecoder. Tests check a size pair,
a nested origin and size, signed zero, NaN and 11 malformed inputs.
The standalone guest checks protocol metadata and size equality. JSON
coding runs on Linux only.

Both signed layouts exited zero after checking transparent gray components,
copying clear over opaque white and drawing a red and green 2×1 source
at x=1. The single draw leaves ten transparent pixels. Tiling repeats
with the same phase across all twelve pixels. Each mode checks every
byte of the 6×2 bitmap in guest memory.

Using the extended output directory in the same host preflight gives
301,804 fixups and 8,651 pages on each layout. The SwiftUI image still
lacks 192 strong names. The first in chained import order is the
EnvironmentValues.openURL property descriptor. This ordering does not
predict execution order.

The pinned swift-corelibs-foundation NSGeometry.swift at lines 89, 182
and 425 consumes only the required fields. Linux Foundation 6.4.2 also
accepted trailing fields in the size, origin and rectangle arrays. The
overlay checks the same behavior while rejecting missing or mistyped
fields. These are Linux coding controls.

Cocotron CoreGraphics/CGColor.m constructs kCGColorClear with
CGColorCreateGenericGray(0, 0). The overlay uses the same constructor.
Ghostty calls the getter at 0x1000946e4 for setBackgroundColor: and
0x100149b3c for CGContextSetFillColorWithColor. Neither site inspects
the component count. The signed guest checks both gray components and
the resulting transparent pixels.
