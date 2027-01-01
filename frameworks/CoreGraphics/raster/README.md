# CoreGraphics raster (Q01-1)

Standalone C11 library for path geometry and coverage rasterization. No
CoreFoundation or Foundation. Q01 calls it behind its `cg_rasterize` boundary;
`cgr_rasterize` has the same shape (edges, fill rule, aa, w, h, float mask, box).

- **Paths** (`cgr_path_*`): move/line/quad/cubic/close, `arc` (CGPathAddArc
  sweep rules: clockwise = decreasing angle, full turn clamps at 2π),
  `arc_to` (tangent arc), `rect`, `ellipse`. Errors are sticky
  (`cgr_path_status`): `CGR_ENOPOINT` for a segment with no current point,
  `CGR_EINVAL` for non-finite input or a negative radius.
- **Flattening** (`cgr_flatten`): quads and cubics split by a curvature bound so
  the chord error stays under `tol` device pixels after the affine map
  (`x' = a x + c y + tx`, `y' = b x + d y + ty`). Arcs become ≤90° cubics.
- **Stroking** (`cgr_stroke_edges`): butt/round/square caps, miter/round/bevel
  joins, miter limit, dashes with phase (odd counts repeat; an all-zero pattern
  strokes solid; on a closed subpath a dash running over the start rejoins
  the first dash with a join). The stroke is built in user space and mapped,
  so non-uniform transforms skew the pen as CoreGraphics does. A zero-length
  subpath paints only with round caps; a zero-length dash keeps its direction.
- **Rasterizing** (`cgr_rasterize`, `cgr_fill_a8`, `cgr_stroke_a8`): nonzero and
  even-odd. `aa=1` is exact area coverage (each row split into strips at edge
  ends and crossings, trapezoids accumulated per cell); `aa=0` samples pixel
  centres, half-open top-left. A8 masks store `round(255 × coverage)`.

`CGR_DEFAULT_TOLERANCE` is 0.02 device pixels.

## Check

```sh
frameworks/CoreGraphics/raster/check.sh            # needs cc + python3
CAIRO_PYTHON=python3 frameworks/CoreGraphics/raster/check.sh --record
```

`tools/check.py` builds with `-Wall -Wextra -Werror -Wshadow -Wconversion`,
runs `tests/unit.c` (error paths), renders the 51 vectors in `vectors/v0.json`
through `tests/run.c`, and grades them against `reference/cairo/*.pgm`
(frozen; digests in `MANIFEST.json`, tied to the vectors' sha256). It then
checks five fills against their analytic areas (0.5%), and builds two
negative-control mutants that must fail every vector carrying their tag:

| mutant | define | tag | vectors |
|---|---|---|---|
| nonzero ⇄ even-odd swapped | `CGR_MUTANT_SWAP_FILL_RULE` | `fill-rule` | 10 |
| closed-path dash not rejoined at start | `CGR_MUTANT_NO_DASH_REJOIN` | `dash-rejoin` | 2 |

With pycairo available (`CAIRO_PYTHON`), it also reruns `tools/oracle_cairo.py`
in a separate process and requires the fresh masks to match the frozen ones
within 2/255. `--write-reference` refreezes them (only when vectors change).

Tolerance: a pixel is "bad" if it differs from Cairo by more than 32/255.
Anti-aliased vectors allow 0 bad pixels and mean diff ≤ 1.0; the aliased ones
allow 8 bad pixels, since Cairo snaps to 24.8 fixed point and flattens
differently, which flips a few centre-sampled boundary pixels.

## Limits

- Coverage is per-pixel area, as Cairo's; CoreGraphics' own AA may differ by
  a few levels on edges. No Apple-rendered oracle yet.
- Stroke outlines are unioned by nonzero winding, so even-odd is meaningless
  for strokes (as in CG).
- The pairwise crossing search is O(k²) per row in active edges; fine for UI
  paths, slow for paths with thousands of edges on one row.
