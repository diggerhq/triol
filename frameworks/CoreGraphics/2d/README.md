# Q01: CoreGraphics 2D (bitmap contexts)

An original C11 implementation of the 2D part of CoreGraphics. It covers:

- `CGContext`: bitmap contexts only
- `CGPath`, `CGAffineTransform`, `CGColor`/`CGColorSpace`, `CGImage`, `CGGradient`
- clipping, all 28 blend modes, and transparency layers

The public header `include/CoreGraphics/CoreGraphics.h` declares the Apple struct layouts, enum values and function names. These are interface facts, taken from the public documentation. No Apple SDK header, framework or source code was used. No third-party code was imported either: the brief suggested Skia, but it was not vendored (see "Rasterizer" below).

## Commands

```sh
frameworks/CoreGraphics/2d/check.sh            # build (-Werror), unit, grade 60 scenes, negative control
frameworks/CoreGraphics/2d/check.sh --record   # the same, and copy the verdicts into evidence/
CAIRO_PYTHON=python3 frameworks/CoreGraphics/2d/check.sh   # also re-render the Cairo oracle and compare hashes
```

The script needs `cc` and `python3`. Two steps are optional: with `clang`, it checks the arm64-apple-macos14 freestanding compile and layout asserts; with pycairo, it checks that the oracle reproduces. Build products go to `build/` (git-ignored) or to `$Q01_BUILD`.

## Layout

| Path | What |
|---|---|
| `include/CoreGraphics/CoreGraphics.h` | public API, with Apple values |
| `src/` | geometry, path, scan-converter (`raster.c`), stroker, colour, image, context/compositor |
| `tests/unit.c` | 96 checks: API behaviour, pixel formats, layers, blends, and trap lines via fork |
| `tests/layout.c` | `_Static_assert`s of sizes, offsets and enum values (host and arm64-apple-macos14) |
| `tests/harness.c` | scene interpreter that writes `.rgba` |
| `tests/stubs/CoreFoundation/CFBase.h` | **stub** CF typedefs (N02 Foundation is not on main) |
| `scenes/` | the 60 frozen scenes and their format |
| `reference/cairo/` | the same scenes rendered by Cairo 1.18.6 (proxy oracle), with `MANIFEST.json` |
| `tools/oracle_cairo.py`, `tools/grade.py` | oracle renderer; grader built on E03 `qa.visual.compare` |
| `tests/bench.c`, `tools/bench_cairo.py`, `tools/perf_report.py` | fill-rate measurement (perf row) |
| `evidence/` | recorded verdicts (`grade.json`, `negative.json`, `perf.json`) |

## Grading

Each scene is rendered by this library and by Cairo. Both are composited over mid-grey and compared with E03 `qa.visual.compare` at its default tolerance (delta 2.0, edge_min 10, aa_ratio 0.35, max_bad 0).

For the negative control, the harness swaps winding and even-odd. The six scenes where the fill rule matters must then fail the comparator.

Cairo stands in for the Mac. Comparing against real Mac PNGs and grading a guest run are both **blocked**: there is no Mac and no guest yet.

## Fill rate

`tests/bench.c` draws five fixed workloads on a 512×512 RGBA8 context through the public API only:

- an opaque rect
- an AA circle
- an even-odd star at alpha 0.8
- 64 half-alpha circles
- a linear gradient

It reports canvas Mpix/s, computed as 512²·frames/s. `tools/bench_cairo.py` times the same shapes in Cairo, and `tools/perf_report.py` writes them side by side to `perf.json`.

A work guard checks that the work was done: every frame must be byte-identical, and the rect and the circle must cover their analytic area within 0.5%. The `--no-draw` mode is the negative control, and the guard must reject it. The only speed gate is a floor of 1 Mpix/s, which catches pathological regressions and is not a target.

Recorded on the Linux x86_64 worker host, this renderer reaches 1–19% of Cairo's rate (`evidence/perf.json`). Cairo has SIMD span fillers; this renderer composites per pixel in double precision.

The rasterizer sits behind the CG API (`cg_rasterize` in `src/raster.c`), so a faster backend such as Skia can replace it without changing the API.

## Semantics chosen

- Device space is y-up, and row 0 of memory is the top row. Paths are stored in device space; strokes are computed in user space and then transformed.
- Coverage × clip lerps between the destination and the blend result. This stays bounded for every mode. Global alpha scales the source.
- Blend modes follow the PDF 1.7 formulas (separable, non-separable HSL and Porter-Duff). PlusDarker follows Apple's description, `max(0, 1 - ((1-D) + (1-S)))` with alpha added. It is not in the oracle scenes, so it is ungraded.
- Gradients interpolate straight (unpremultiplied) colour, then premultiply.
- A transparency layer starts with alpha 1 and Normal blend. `End` composites the layer using the alpha, blend and clip that were current at `Begin`.
- Curves are flattened to 0.025 device px.
- Unimplemented entry points write `T0 UNSUPPORTED 0 <token>` to stderr and then trap. The token is the snake-case function name without `CG`, at most 32 characters. The weak symbol `tirol_cg_unsupported` can be overridden. The launch number is 0 because the library cannot know it.

## Rasterizer

The brief named Skia (BSD-3). Skia is a large C++ import that would need A11 review, needs a C++ toolchain for the guest, and brings its own look. The brief's Stubs rule allows "an open-source rasterizer", so this is an original scanline coverage rasterizer instead: 16× vertical and exact horizontal area accumulation, with non-zero and even-odd rules. It can be replaced later without changing the API.

## Limits and unknowns

- Not implemented (they trap): shadows, text/glyphs, patterns, shadings, `DrawTiledImage`, PDF contexts, `CGDataProvider`-backed images, colour management.
- Whether Mac output matches within E03 tolerance is unknown. Differences would most likely come from AA coverage, gradient dithering and the colour space (Mac uses sRGB/Display P3 matching; here, device values are passed through).
- Gray→RGB is replication and CMYK→RGB is naive: no colour management.
- A layer's `rect` argument is ignored: layers are full-size.
- Dashes on closed subpaths do not rejoin across the start point.
- Refcounts are not atomic (single-threaded).
- The CF/NS types are stubs until N02 lands.
