# U07 Auto Layout and stack views

Constraint-based layout for Tirol's AppKit: `NSLayoutConstraint`, layout
anchors, priorities, intrinsic content size (hugging and compression
resistance), an original Cassowary solver, `NSStackView`, `fittingSize` and
constraint-based window sizing.

```sh
frameworks/AppKit/layout/check.sh     # needs clang and libobjc4 (Debian)
```

## Pieces

- `solver.{h,c}`: incremental Cassowary (Badros, Borning, Stuckey 2001) in
  plain C. Required and weighted constraints, fixed maxima, and failure
  atomicity: an unsatisfiable required constraint leaves the solver as it was.
  Edit variables (`suggestValue`) are not in this slice; each layout pass
  builds a fresh system.
- `Layout.{h,m}`: the AppKit layer. One solve per root view, in a y-down
  layout space; frames are converted back per superview (flipped or not).
  Pass order: root size, autoresizing-mask translation, stack views, user
  constraints in activation order, intrinsic size. A required user constraint
  that cannot be added is logged and broken (`tl_isBroken`).
- `TLConstrainedContentSize(contentView, proposed)`: for U01's `NSWindow`. The
  window proposes its size at `NSLayoutPriorityWindowSizeStayPut` (500), so
  constraints above 500 resize the window and those below do not.
- Unimplemented or invalid entry points trap as `T0 UNSUPPORTED 0 <what>`
  through `U07Unsupported` (the Mac raises an exception for invalid ones):
  `layout_baseline`, `layout_invalid_argument`, `stack_distribution`
  (FillProportionally, EqualCentering), `stack_alignment`, limits.

## Evidence in check.sh

- Solver unit tests (`tests/solver_test.c`).
- 13 frozen constraint sets (`tests/layout.m`), compared byte-for-byte with
  `tests/expected.txt`; the unsatisfiable set's log with
  `tests/expected-log.txt`. Expected values are hand-derived from the
  equations, **not Mac captures**.
- Four expected traps.
- Negative controls: two mutants (priorities flattened; user constraints
  applied in reverse, which breaks the other constraint) must fail the frozen
  sets.

## Interface needed from U01

The stub in `tests/AppKit/NSView.h` lists it: `frame`, `setFrame:`,
`superview`, `isFlipped`, subview enumeration (`tl_subviewCount`,
`tl_subviewAtIndex:` until NSArray exists) and a debug name for logs. Per-view
layout state lives in a side table here, so U01's ivars are untouched.

## Not yet

RTL (leading == left), pixel rounding to the backing scale, autoresizing masks
other than the default, hidden-view detaching in stacks, layout guides,
`NSArray`/`NSString` entry points, `updateConstraints`/`layout` passes and
needsLayout scheduling, edit variables for live resize.
