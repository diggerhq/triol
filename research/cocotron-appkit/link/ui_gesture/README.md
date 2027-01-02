# Gesture and drag replay

This host-only experiment extends the button replay by 21 strong names at
ordinal 22 of the pinned Ghostty ARM64 main. The restricted SwiftUI image
exports 388/654 strong and two weak names. 266 strong names remain.

Use the Swift 6.4.2 and LLVM 21.1.8 setup from ui_button. From
research/cocotron-appkit, pass the successful button output as the last
input and a fresh output path.

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_gesture/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$BUTTON_OUTPUT" \
  "$scratch/out"
```

The checker pins the previous exports and installed providers, checks the
linker-signed image's ten loads, 287 positive nonweak imports, 368 binds and
1,631 rebases, and compares all 21 names with an independent client's
undefined symbols. The client links with the full object for access to test
SPI. Making the associated recognizer concrete changes its DragGesture
conformance demand from Mc to WP even though the library can still emit Mc.

Ghostty passes distance 10 in d0, space in x0 and result storage in x8 at
0x10007cfe0. It reads location at 0x10007d134 and saves translation from
d0/d1 after 0x1000fb338. The checker inspects these conventions in the
generated constructor and getters. Darwin uses the installed CGFloat overlay
and HostingKit's imported CGPoint and CGSize. Linux uses Foundation geometry.

The separate Linux client drives one preselected view path at a time.
It supplies global samples, fixed origins and a tap count on release.
A high-priority attachment is considered before descendants, an ordinary
one after them. The first recognizer to accept wins until release or cancel.
Distance is inclusive and measured from down. Repeated positions are
coalesced and release delivers its own final value once, even if it first
crosses the threshold. Cancellation clears tracking without an end callback.
The client also checks a return inside threshold, invalid input, missing
spaces, masks, priority and tap suppression. Button and layout tests rerun.

There is no platform input, hit testing, tap timing, multi-pointer routing
or guest staging. Gesture protocol internals, graph layout and full binary
compatibility remain unverified. Original Apache-2.0 implementation based
on public interfaces, measured symbols and local compiler output.
