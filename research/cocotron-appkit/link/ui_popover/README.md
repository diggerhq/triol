# CPU popovers

Ghostty presents three popovers, all as
`.popover(isPresented:arrowEdge: .bottom) { … }` (Pill.swift,
SecureInputOverlay.swift, TerminalView.swift; SurfaceView.swift passes
`position.popoverEdge`). The client builds the default attachment anchor
`.rect(.bounds)` itself, so it imports the enum case, the enum's metadata
accessor and `Anchor<CGRect>.Source.bounds`, and calls the modifier and its
opaque descriptor out of line. See imports.txt: five strong names.

- `Anchor` and `Anchor.Source` are frozen around one retained reference; no
  `Anchor` metadata is imported. `PopoverAttachmentAnchor` stays resilient.
- CGRect mangles as `So6CGRectV` on ARM64, where it comes from
  the AppKit headers behind HostingKit, like CGPoint in `position(_:)`, so
  Popover.swift imports HostingKit and ColorKit on macOS as ui_layering does. The Linux build uses
  Foundation's CGRect, so only the ARM64 check proves those two names.
- Result builders are not in this stack; `content` takes a closure as the
  client already built it. The attribute does not affect the ABI.

## Behavior

The modifier leaves the source's layout and pixels unchanged. While
presented it marks the source's frame as a layout target and reports the
presentation to a `PopoverSession` collected through the environment
(`@_spi(Tirol) onPopover`), the same way buttons report through `onButton`.
After layout the session:

- attaches the popover to the anchor's edge (`arrowEdge` names the anchor's
  edge), flipping to the opposite edge when only that one has room, and
  slides it along the edge to stay inside the window;
- renders the content in the presenter's environment onto a rounded panel
  with an 8-point arrow pointing at the anchor's center, kept clear of the
  corners (centered on a side too short for that);
- exposes the content's `ButtonControl`s, so Ghostty's Disable button sets
  its binding to false;
- on a press outside every popover closes them all and returns false, so the
  press continues to the window; a press inside returns true;
- on Escape (`cancel()`) closes the most recent popover.

Popovers inside popover content are not collected.

## Check

Part of the shared routing build: `python3 link/ui_routing/check.py --popover`
(implies `--transition`) adds Popover.swift, the Linux host and
PopoverDemand.swift, and exports `_$s7SwiftUI4EdgeOMn` outside the measured
group because the optimized client takes Edge's descriptor. Host.swift covers placement on all four edges, flipping,
sliding, the arrow, the three anchor forms, an invalid rect, unchanged
window pixels, buttons, outside presses and Escape. Each of these mutations
fails it: no flip, no slide, no layout target, no dismissal outside, Escape
closing the first popover, no button collection, no arrow clamp, and
ignoring the anchor rect.
