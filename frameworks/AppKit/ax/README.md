# frameworks/AppKit/ax — accessibility (U11)

The NSAccessibility protocol on views, controls and windows, the AXUIElement client API, and an AX server that serves an app's tree and actions to the host harness (E02/E03). Original Objective-C, Apache-2.0.

| File | What it is |
|---|---|
| `NSAccessibility.h/.m` | `NSView`/`NSWindow` categories and `NSAccessibilityElement`: role, subrole, title, label, value, identifier, parent, children, frame, enabled, focused, press; setters that override the class default. Non-element containers are flattened, hidden views skipped, title-bar chrome (close/minimize/zoom, title text) added to windows. |
| `AXUIElement.h/.m` | `AXUIElementCreateApplication`, `CopyAttributeValue/Names`, `GetAttributeValueCount`, `CopyActionNames`, `PerformAction` (`AXPress`), `GetPid`, `SetMessagingTimeout`, `AXValue*`, `AXIsProcessTrusted`, public `kAXError*` codes. Elements never retain their object: a forgotten or reused object reports `kAXErrorInvalidUIElement`. |
| `AXServer.h/.m` | JSON lines over a pair of fds: `hello`, `ax` (the whole tree, in GuiProbe's raw shape), `press` by identifier path, `quit`. Fixed limits (1024-byte request, 40 levels, 5000 nodes), each reported. |
| `tests/` | **Test configuration only**: stub Foundation and AppKit (U01/U03 are not on main), the E02 stand-in app rebuilt on them, client unit checks, the grader and `vectors.json`. |

## Check

```sh
frameworks/AppKit/ax/check.sh                 # Debian: apt install clang libobjc4 python3
OBJC_LIBS="-L$LIBOBJC2/lib -lobjc -Wl,-rpath,$LIBOBJC2/lib" frameworks/AppKit/ax/check.sh   # GNUstep libobjc2
```

About 5 s, no network, no QEMU. It runs 39 client checks, checks that an unimplemented entry point traps as `T0 UNSUPPORTED 0 ax_set_attribute_value` (exit 77), then `tests/grade.py`: each case in `tests/vectors.json` drives the stand-in through the AX server, converts the tree with E02's own `to_e03` (`qa/reference-gui/gui.py`) and diffs it with `qa/visual/axdiff` against the **Mac capture** in `qa/reference-gui/evidence/mac-1/run1`.

| Case | Expectation |
|---|---|
| `initial-structure` | roles, identifiers, titles, values, enabled/focused, hierarchy and order equal the Mac `initial` capture |
| `done-after-press` | after `press main/ok` over AX the tree equals the Mac `done` capture (status reads "Hello, Ada Lovelace") |
| `negative-unlabeled-ok` | the OK button without its label fails with `ATTR window[main]/button[ok] title` |
| `negative-unpressed` | without the press the status text differs from `done` |
| `initial-frames` | frames recorded, not graded (see limits) |
| `protocol` | server responses to good, malformed, unknown and over-long requests |

## Host contract

What the AX layer sends to views and windows is listed at the top of `NSAccessibility.h`. Two things the real AppKit must add: every view's and window's `-dealloc` calls `TirolAccessibilityForget(self)`, and a switch-type `NSButton` answers `-tirolAccessibilityRole` with `AXCheckBox` (AppKit has no public getter for the button type).

## Limits

- Frames: the structure matches the Mac; geometry does not yet. Controls are 1 pt off on each edge (the Mac reports the cell's alignment rect, a U03 fact) and the title text's x depends on title-bar font metrics (X02/U01). Window and progress bar frames match.
- Not implemented, each traps as `T0 UNSUPPORTED <launch> ax_<name>`: system-wide element, setting attributes (typing over AX), hit testing, parameterized attributes, observers/notifications.
- The trap record goes to stderr, as U01 does; routing it to the kernel's serial record needs a call from B02.
- The server talks over an fd pair (stdin/stdout). A socket or guest-to-host channel is a later step.
- Strings are interned NSStrings, not `CFSTR` literals: constant strings need the real Foundation's class.
