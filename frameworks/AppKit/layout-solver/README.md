# U07-3 layout solver

Standalone C99 Cassowary solver for Tirol's Auto Layout. No Objective-C or
AppKit dependency. It starts from U07's original solver (worker/U07 c1519f9)
and is a drop-in for `frameworks/AppKit/layout/solver.{h,c}`: every U07
declaration is unchanged, and U07's own check passes with these two files
copied over its own.

```sh
frameworks/AppKit/layout-solver/check.sh   # needs a C99 compiler; clang + libobjc4 add the U07 drop-in run
```

## Added to U07's solver

- **Edit variables.** `tl_solver_add_edit(s, var, strength, value)`,
  `tl_solver_suggest(s, var, value)`, `tl_solver_remove_edit`. A suggestion
  shifts row constants and the **dual simplex** repairs any negative
  restricted row, so each live-resize step re-solves without a rebuild.
- **Priority modes.** `tl_solver_set_mode(s, TL_MODE_LEXICOGRAPHIC)` makes
  priorities strict: the objective is one row per distinct strength,
  compared lexicographically, so no amount of lower-priority error buys any
  higher-priority error. `TL_MODE_WEIGHTED` (default) is U07's behaviour.
- **Pixel rounding.** `tl_round_to_scale` and `tl_round_span` round to the
  backing scale (1 or 2), half up, by edges so abutting views stay abutting.
- **RTL.** `tl_attr_terms(x, attr, dir, k, t)` gives the terms of a layout
  attribute. Under RTL leading is the right edge and trailing the left edge,
  on a mirrored axis, so a positive constant always points toward trailing.

## Evidence in check.sh

- `tests/u07_solver_test.c`: U07's solver tests, unchanged.
- `tests/solver_test.c`: the additions (weighted vs lexicographic on the
  same system, level ordering and overflow, edits with clamping and two
  competing edits, rounding, RTL mapping).
- `tests/sets.c`: U07's 13 constraint sets re-expressed in C in U07's
  order, in both modes and both directions, compared with
  `tests/expected.txt`:
  - the LTR results equal U07's `tests/u07-expected.txt` in both modes;
  - RTL frames mirror LTR (`x' = W - x - w`) for every set without
    left/right attributes (all but `autoresizing`);
  - live resize: the root size is an edit pair at 510
    (NSLayoutPriorityDragThatCanResizeWindow; 50 for `stack_fitting`) moved
    from 100x100 to 1000x1000 in 50 steps of 18; after every step all
    variables equal a fresh solve with the edit as a plain constraint;
  - every frame at every step rounds onto the pixel grid at scales 1 and 2,
    moving by less than one pixel.
- Mutants: `TL_MUTATE_SKIP_DUAL` (stale solution after suggest) must fail
  `window` step 8; `TL_MUTATE_RTL_LEADING_LEFT` must fail the `pin` RTL vector.
- U07 drop-in (when clang, libobjc4 and commit c1519f9 are available).

Expected values are derived from the equations, **not Mac captures**.

## Not yet

Constraint removal other than edits (U07 rebuilds per pass), pixel-snapping
inside the solve (rounding is applied to solved frames), Mac reference
captures of RTL and live-resize frames.
