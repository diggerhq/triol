# Environment storage and the AppKit hosting boundary

This host-only extension to #721 adds the measured ObservableObject
environmentStore key path and the generic NSHostingView subclass. The
path indexes the existing typed store with a hashable type token. The
separate Linux client tests replacement and nil removal, a second model
type, snapshot isolation, live binding writes and root replacement through
View dispatch into Text runs.

The ARM64 class stores that same HostingRoot, calls NSView's designated
initializers and marks the view for display on root assignment. A pointer
typedef imports the real Foundation NSCoder type. Decoding without root
content is unavailable. Snapshot traversal is explicit. There is no drawing,
automatic subscription, size negotiation or guest execution in this test.

## Replay

Use the #720 and #721 inputs and outputs with Swift 6.4.2 and LLVM 21.1.8.
From research/cocotron-appkit:

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_host/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$KEY" "$scratch/out"
```

COMBINE is the signed native framework binary, KEY is #714 Key.swift.
For split checkouts pass --pins (#720 pins.json), --objects (#721
Objects.swift), --binding (#719 BindingState.swift), --structure (#718
Structure.swift), --font, --color, --text and --gradient (their respective
link/ui_* directories). The checker uses the frozen Transaction copy from
#720. It never modifies those earlier outputs.

## ARM64 evidence

Ghostty stores the path returned at 0x10001729c with its object. At
0x1000172cc root initialization takes content by address in x0 with self
in x20. At 0x100087158 the setter takes the new root by address. The weak
coder call at 0x10008fb40 passes the coder and content in x0 and x1.
Host.ll checks these result and argument shapes for the main initializer
and setter and checks the optional coder result. NSView appears as a
symbolic superclass reference (So6NSViewC) in Swift metadata. The checker
verifies AppKit exports the class separately. This does not verify runtime
class lookup, subclass layout or Objective-C dispatch.

The strict linker-signed image has 285 of 654 strong names and both weak
coder names, 280 strong imports, 340 bind sites and 920 rebases. Omitting
Host.o loses exactly the seven names. Observed SHA-256
`b5fc5d30de833ef0ada676a2d675612d828de0955fdbb1248b05ba2986247b48`.

Original Apache-2.0 host experiment using public API shapes, measured
call sites and the source-built Darling SDK. No binaries included.
