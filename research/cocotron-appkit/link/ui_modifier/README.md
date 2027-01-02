# Measured modifiers and stacks

Host-only extension of #725. Original Apache-2.0 experiment based on public
API shapes, local Swift 6.4.2 output and observations of the pinned ARM64
Ghostty main. No application bytes, guest staging or system SDK required.

## Replay

Use #725's source tree, Swift and LLVM 21.1.8 tools, provider pins and
successful output. From research/cocotron-appkit run

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_modifier/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$REPRESENTABLE_OUTPUT" "$COLOR_DIR" "$HOST_DIR" \
  "$scratch/out"
```

The numeric, base, direct, transaction and observation directories come
from #711, #708, #716, #720 and #721. Pass the signed Combine file and
#725 output directory, then the ui_color and ui_host directories of #712
and #722. The checker rebuilds graph consumers with layout nodes and
module-visible depth access in scratch. Guides.swift replaces the whole
Values.o input including UnitPoint getters, so the Swift module and
layout use the same guide identities. It uses local integers for guides.
These are not interchangeable with another image's private keys.

## Evidence and limits

* The Linux client executes a custom modifier, nested frames, signed
  offsets and padding, constrained proposals, horizontal, vertical and
  overlay placement, list flattening and error cases. It passes a test
  measure function for styled runs. The engine takes dimensions from
  its caller for text and from the mount for platform views. Stacks use
  ideal sizes along their main axis and propose the available cross axis.
  There is no priority negotiation, shaping, clipping or renderer.
* Mixed.swift compiles separately for ARM64. It uses a native NSView,
  checks placement next to Text and assigns its frame. Mixed links this
  client with Full.o and real providers because the partial framework
  exports only measured names. The client is **link-only**. The Linux
  test does not simulate AppKit.
* The pinned call at 0x10001a868 uses x8 at offset 32 after Text. The
  three subsequent 16-byte copies match the 48-byte frame. The checker
  verifies stores for the two optional lengths and the alignment pair.
  The combined image retains #725's 312 strong and two weak names, adds
  18 modifier and 11 stack names and leaves 313 of 654 strong unresolved.
  It has 283 positive, nonweak imports, 347 binds and 1,311 rebases.
* The checker repeats the 28 View and five NSViewRepresentable reference
  block checks. It inspects the ModifiedContent generic View table and
  four concrete modifier tables including Body and its conformance.
  Ghostty imports those concrete tables but no ViewModifier requirement
  block. The modifier sequence follows the local View pattern. Rebuilding
  with single and list swapped preserves exports and reverses those slots
  in all four tables. This checks sensitivity, not Apple's private ABI.
  Graph payloads, modifier calling conventions and generic stack layouts
  remain experimental. No claim of application execution.
