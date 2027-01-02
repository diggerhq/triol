# UIFoundation text layout comparison

Run `python3 -IB link/fragments.py "$src" "$work"` with the pinned source
tree and an unused scratch directory. The script builds the 48 UIFoundation
units from appkit.py and relinks with NSATSTypesetter, NSTextLayoutFragment
and NSTextLineFragment. For a combined build, add only those three objects
from UIFoundation.inputs to the existing provider.

In digest-checked scratch copies, omit the catch-all message signatures
and forwarding methods. Unknown messages can raise exceptions. Restoring
the NSATSTypesetter forwarding methods must fail the selector check.

The three class imports become local definitions. The diagnostic gains
38 exports and 19 dependencies on CoreText, CoreGraphics, dispatch and
the Objective-C runtime. Its 224 flat imports require separate provider
checks. The comparison does not test glyph placement, rendering or guest
startup. Neither image belongs in the guest.
