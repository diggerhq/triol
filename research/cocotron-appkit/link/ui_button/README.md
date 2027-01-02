# Measured SwiftUI buttons and styles

Host-only extension of #726. The 26 names in imports.txt come from the
pinned ARM64 Ghostty main at ordinal 22. All are new strong names. The
partial image reaches 367/654 strong plus two weak exports, leaving 287
strong unresolved. The linker-signed build has 284 positive nonweak imports,
357 bind sites and 1,476 rebases. No diagnostic image goes to a guest.

## Run

Use #726's Swift 6.4.2 and LLVM 21.1.8 setup. From research/cocotron-appkit:

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_button/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$LAYOUT_OUTPUT" \
  "$scratch/out"
```

Use the same installed providers and arguments as link/ui_modifier/check.py
through the Combine file, then the ui_color and ui_host directories and the
successful #726 output directory. The checker pins the prior export list,
extends the pinned Layout.swift in scratch with a background sized to the
measured label and rebuilds all graph consumers. It leaves prior receipts
and installed modules untouched.

## Controls

- A separate Linux client runs the localized, string and custom label
  constructors. It checks label construction once, inherited and nested
  styles, pressed snapshots, drag out and back in, cancellation, release
  outside, repeated release, primitive trigger and the depth limit. The
  earlier layout client runs against the rebuilt module too.
- The separate ARM64 client references all 26 names. It also links directly
  with the source-built objects and providers because its testing API is
  outside the restricted export list. The ButtonStyle requirement offsets
  36, 44 and 52 match the reference block at 0x100f40440. Ghostty passes
  indirect label storage in x8 at 0x1000fb624 and tests w0 after reading
  isPressed at 0x1000fb664. The checker inspects the two emitted getters.
- Replacing the label's opaque body with concrete AnyView in a separate
  module changes the client's label conformance reference from the measured
  descriptor (Mc) to the direct witness table (WP). This control catches a
  mismatch that checking only the library export list would miss.

The local host collects controls per traversal and supplies pointer state
explicitly. Snapshots redraw an individual styled label. Custom primitive
styles own their trigger. Plain and prominent appearances are local policies.
No platform event loop, hit testing, focus, accessibility or native button
rendering is claimed. Private graph and configuration ABI remain unverified.

Original Apache-2.0 experiment based on public API shapes, pinned import and
caller observations, and locally compiled Swift. No binaries included.
