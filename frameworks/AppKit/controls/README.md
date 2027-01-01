# U03 · AppKit controls and cells

Run `frameworks/AppKit/controls/check.sh` on Linux with Clang and GNU
libobjc.so.4 (Debian packages `clang libobjc4`). It compiles `Controls.m` to
an arm64 Mach-O object (compile only), checks `metrics.tsv` against the code,
then builds and runs the host replay and its negative controls.

## What is here

`Controls.h`/`Controls.m`: NSCell, NSActionCell, NSControl and, in ticket
order, NSButton (momentary, push on/off, toggle, switch, radio, on/off, with
mixed state and radio groups), NSTextField (label and editable), NSSlider,
NSPopUpButton (pop-up, not pull-down), NSSegmentedControl (select one, select
any, momentary), NSStepper, NSProgressIndicator (bar and spinning),
NSImageView and NSBox (primary and separator). Manual reference counting on
one UI thread. E04 has not published a ranking yet, so the order is the
ticket's.

Tracking follows the AppKit shape: `-[NSControl mouseDown:]` runs
`-[NSCell trackMouse:inRect:ofView:untilMouseUp:]`, which pulls events until
mouse-up. Button-like cells act on mouse-up inside (`sendActionOn:` defaults to
left-mouse-up); leaving and re-entering the control resumes tracking. Sliders
track until mouse-up and, when continuous, report every change. Steppers step
and act on mouse-down. A nil target walks first responder, views, window.

Drawing is Tirol's own flat look: every control emits primitives
(`U03Draw`: fill, stroke, bezel, text, check, dot, dash, arrows, knob, image)
with roles (face, pressed, accent, track, ink, dim, field). No Apple artwork.
Frames come from `metrics.tsv` (regular size). Those numbers are hypotheses
until a Mac capture (C01) measures them.

## Test vector

`tests/input.tsv` replays clicks, drags and keys into one window holding every
control (`tests/replay.m`). Columns: version 0, type (1 down, 2 up, 6 drag,
10 key; 900 prints frames, 901 runs a draw pass), window x, y (y up) and
characters. `tests/expected.txt` is the resulting action/target trace, frames
and draw list. It was produced by this code and reviewed by hand: it pins
behaviour, it is not a Mac reference.

Negative controls in `check.sh`:

- a copy of `Controls.m` whose button cell sends on mouse-down must fail the
  trace grader (every button/popup/segment action follows a mouse-up) and
  differ from the expected trace;
- an unknown event, a tracking loop with no mouse-up, and a key during
  tracking must each end in `T0 UNSUPPORTED 0 <what>` with status 77.

## Stubs (tests only)

- `tests/Core.h`, `tests/stub.m`: NSObject root, NSString, NSEvent,
  NSResponder, NSView, NSWindow standing in for U01 (worker/U01 265783f) and
  Foundation. Names under `ADDITIONS` in `tests/Core.h` are not in U01.
- Ports `U03NextEvent` (stdin), `U03TextWidth` (7 pt per character) and
  `U03Draw` (prints the primitive).

## Interfaces U03 needs from others

- U01: mouse-up and mouse-dragged events and responder methods, NSEvent
  `characters`, NSView `bounds`, `setFrame:`, `setFrameSize:`,
  `convertPoint:fromView:`, `setNeedsDisplay:`, subview access, and
  `nextEventMatchingMask:` (here `U03NextEvent`).
- Text system: string advance (`U03TextWidth`) and a field editor.
- Renderer: the `U03Draw` primitives.
- Foundation: NSString, `-class`, autorelease.

## Limits

No field editor, selection or IME (editable fields edit in place, printable
ASCII, delete and return); no menus (the pop-up draws no menu, only item
geometry); no timers, so no stepper autorepeat or spinner animation; no
pull-down pop-ups, accelerator buttons, custom box types, key equivalents,
focus ring, accessibility, small/mini sizes or bindings. These trap as
`T0 UNSUPPORTED` where reachable.
