# SwiftUI gradient values

Nine strong imports at ordinal 22 of the pinned Ghostty ARM64 main
cover Gradient.init(colors:), Angle metadata and the linear, radial and
angular constructors and descriptors. The earlier layout_values/Values.S
already provides topLeading, center and bottomTrailing. Its Swift calling
convention returns two doubles in d0 and d1. The frozen UnitPoint stores
two numeric CGFloat values in that order and defines no competing getters.

## Host check

Use Swift 6.4.2 and LLVM 21.1.8 with the L15 cache, #684 runtime, signed
SDK, Darling sources and pinned ARM64 main used by #712. From this
directory, point COLOR at the ui_color directory from #712 40ccccf0.
Use that check's output directory, the same #707 Values.swift and #709
Environment.swift and the output directories from #711, #708 and #710.
Use a fresh work path outside the repository.

```sh
scratch=$(mktemp -d)
python3 -IB check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$VALUES" "$ENVIRONMENT" "$FONT_OUTPUT" "$BASE_OUTPUT" "$ANIMATION_OUTPUT" \
  "$COLOR" "$COLOR_OUTPUT" "$scratch/out"
```

The Linux client uses the #711 numeric overlay and #712 Color source.
The ARM64 compiler emits only Gradient.o using Swift primary-file mode.
The link reuses the unchanged Color and Font object plus prior objects
and providers, checking hashes against the #712 manifest. Link Gradient.o
first for the recorded fixup layout. Two runs produced SHA-256
`0053f3a67932f11b18a6d8b4e69becbea4f22d65e7bef03788225418ff510715`.
The signed image exports 220 of 654 strong names, with 188 bind sites,
577 rebases and 153 strong imports. New bindings are libSystem atan2
and hypot plus the Swift bridge object value witness table. Omitting Gradient.o must fail on exactly the nine measured names.
Inspect inputs.json, trace.json, bindings.json, exports and remaining.

## Constructor ABI

In the pinned ARM64 slice, 0x100100128 saves the array result in x20
then passes it in x0 to LinearGradient at 0x100100158. The radial call
at 0x10006f144 uses the pointer directly. The previous resilient Gradient
returned indirectly and the outer constructors dereferenced x0 again.
Freezing the single-array Gradient makes the constructor return x0
unchanged. The outer values stay resilient and write through x8.

The angular caller at 0x10006f0d4 supplies d2 and reads five words
through offset 32. We store the center and a start and end angle one
turn apart. The field interpretation is a local choice. The previous
32-byte layout left the last word unwritten. The compiler IR check
rejects both the original indirect argument and that short layout.
Inspect Gradient.ll for the direct pointer and four double stores.

## Sampling choices

The sampling SPI exercises value behavior independently of a view host.
It resolves evenly spaced stops for the supplied scheme, interpolates
premultiplied linear RGB and returns encoded components. Empty gradients
and invalid geometry yield nil. A single color fills the domain. Fractions
outside the unit interval clamp to endpoint colors.

- Linear projection uses actual bounds in points. A collapsed axis yields the final stop.
- Radial distances use points. Reversed radii reverse the ramp. Equal radii form a hard edge at the specified radius. Negative radii are invalid.
- Angular progress wraps one clockwise turn in downward-positive coordinates. The center and seam select the first stop.

These are local sampling choices. No Apple parity, rendering or guest
execution is established. Keep the image out of the guest store.
Original Apache-2.0 code based on public API shapes, measured names,
standard sRGB transfer functions and analytic geometry.
