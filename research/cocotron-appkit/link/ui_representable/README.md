# NSViewRepresentable with AppKit

This extends #722 in a scratch build. The pinned Ghostty ARM64 main
references 27 strong names including the separately mangled NSViewType
descriptor. Its VisualEffectBackground make witness at 0x1000188a0
returns an Objective-C object directly. Five contiguous reference blocks
supply the order of the View base, two associated types and 11 requirements.

## What runs

- The graph experiment adds a platform leaf to a checked copy of #717
  View.swift and recompiles every graph consumer. Representation mounts a
  native view with its coordinator, passes environment and transaction
  snapshots to updates, and offers explicit teardown. A list contributes
  one element. The body of a leaf is never evaluated.
- The default bridge inherits inputs. Without a custom size, the local
  sizing policy reads native fitting and intrinsic dimensions, then applies
  finite proposed dimensions. These policies and the identity tree are
  experimental. The private graph, layout and context ABI are unknown.
- Client.swift compiles separately against the rebuilt module. Its two
  conformances consume all 27 measured names. The SDK replay checks the
  descriptor order in all five blocks starting with 0x100f355b0. Swapping
  _identifiedViewTree and sizeThatFits in a scratch copy retained the exact
  exports but failed the first block.
- Only Mount.swift, Lifecycle.swift and lifecycle.m enter the standalone
  signed executable. Two real NSViews are attached to a real parent in
  turn. The test checks four updates, identity, needsDisplay, explicit
  removal, double teardown, rejection after teardown and release-driven
  cleanup. The lifecycle program links no SwiftUI image. Neither the
  representable graph nor the separate conformance client runs in guest.

## Run

Use #722's Linux Swift 6.4.2 and LLVM 21.1.8 setup and #724's **stock**
kernel, tstart and signed input layout. From research/cocotron-appkit:

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_representable/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$HOST_OUTPUT" "$LAYOUT" "$TSTART" \
  "$STOCK_KERNEL" "$scratch/out" --color "$COLOR_DIR" --host "$HOST_DIR" --draw "$DRAW_DIR"
```

The outputs are #711, #708, #716, #720, #721 and (after the signed
Combine binary) #722. The three directory options default to sibling
ui_color (#712), ui_host (#722) and ui_draw (#724) directories. Use
absolute paths for split checkouts. The lifecycle check uses the
#681 AppKit pinned in #724. The SDK link uses #720's AppKit pin.

Observed SDK SHA-256
`497a850ce89106ae19e01e8d0f4ee8e0f69de8c1b66f9d4a609ac494205d75a7`.
The linker-signed image has 312 of 654 strong names plus both weak coder
names, 280 strong imports, 342 bind sites and 1,018 rebases. Both standalone
boots exited 37. Inspect remaining, exports, life/s1/serial.log and
life/s2/serial.log. No Ghostty staging or rendering.

Original Apache-2.0 experiment using public API shapes, pinned import and
caller observations and source-built AppKit. No binaries are included.
