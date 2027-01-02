# Focus and keyboard dispatch

## Host checks

Use the [routing recipe](../ui_routing/README.md) with `--keyboard` and
a fresh output directory. The inputs stay the same, including the image
output and UTI_OUTPUT. The original routing mode still uses Shortcuts.o
and Constants.o. Keyboard mode builds Keys.swift in their place.

The independent ARM64 consumer binds all 14 added names and the previous
17 routing names through the restricted export list. The 14 additions
are the methods and opaque result descriptors for two keyboardShortcut
overloads, two focusedValue overloads, focused, onMoveCommand and
onExitCommand. Coverage is 493/654 strong and four weak names. The
combined image has 349 strong imports, 492 bind sites and 2,643 rebases.

KeyboardSession mounts one snapshot. A host selects a branch through
FocusState bindings. The first active branch wins if several are true.
Its focus values and commands come from the innermost scope. Focused
buttons take precedence over unscoped shortcuts. A matching release
activates the button, while repeat, changed focus, mismatched release,
explicit cancellation and remount cannot activate the old control.
The host must call resignFocus on focus loss. Linux tests also exercise
Escape cancelling a pending command, return, move commands, optional
value removal and conflicting shortcuts.

## Signed typed client

From research/cocotron-appkit first complete the #744 typed replay.
TYPED is its output directory with SwiftUI, SwiftUI.swiftmodule and
ObjectiveC.swiftmodule. Use the same two-submit AppKit and seeded
display-input kernel. The checker extracts the matching label headers
from the pinned commit. Only the typed runtime and its existing signed
providers enter the guest. No general graph image or numeric overlay
is supplied.

```sh
git fetch origin refs/pull/744/head
python3 -IB link/ui_keyboard/guest.py "$LAYOUT" "$RUNTIME" "$SRC" "$SDK" \
  "$k/stock/runtime/start/target/debug/tstart" "$scratch/two/seeded/kernel.elf" \
  "$CACHE" "$DRAW_OUTPUT/repeat/AppKit" "$TYPED" "$scratch/keyboard"
```

The borderless window opts into key status. After the first display the
host sends a byte through QEMU serial. The AppKit backend creates events
and NSWindow dispatches to the Swift first responder. The probe verifies
the window, responder, key code, characters, Shift bit, repeat flag and
event order. It shares Keys.swift with the graph build. The typed client
uses the tracker directly and updates its root on a matched release.

Both layouts passed four cases each, with success exit 37 and 8,176
pages. Lowercase q changes Add to I. An unrelated x, uppercase Q and
removing then restoring the first responder during q all preserve Add.
Focus loss causes a second draw of the original pixels. The checker
compares the submitted frame hashes and the complete QMP PPM against
the earlier typed captures. RAMFB publishes at shutdown, so before and
after images come from separate runs. The serial backend supplies pairs
of events. Held keys and physical keyboard hardware are outside this test.
