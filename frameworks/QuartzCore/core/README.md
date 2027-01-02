# M03: QuartzCore core (layer tree, transactions, animations, render server)

`tirol-quartzcore` is a `no_std` + `alloc` Rust crate with no dependencies. The same code
runs in the compositor process in the guest and in host tests.

## Layout

| Path | What |
|---|---|
| `src/geom.rs`, `src/math.rs` | Points, rects, 2D-affine `Transform3D`, own float math (deterministic) |
| `src/value.rs`, `src/layer.rs` | Property values and the layer model: `CALayer`, `CATextLayer`, `CAShapeLayer`, `CAGradientLayer` |
| `src/timing.rs` | `CAMediaTiming` (beginTime, duration, speed, timeOffset, repeat, autoreverse, fill) and `CAMediaTimingFunction` cubic Bézier |
| `src/anim.rs` | Basic, keyframe (linear/discrete) and group animations, key paths incl. `transform.rotation.z`, `transform.scale`, `position.x` |
| `src/transaction.rs` | Client `Context`: CATransaction stack, implicit actions, `disableActions`, completion ids |
| `src/wire.rs` | Commit record `CACM` v0 (seq, txid, commit time, ops) |
| `src/server.rs` | `RenderServer`: atomic apply, replay rejection, presentation tree per tick, damage, frame count, completions |
| `src/render.rs` | CPU compositor: 4x4 supersampling, premultiplied alpha, group opacity, `masksToBounds`, borders, axial gradients |
| `src/backend.rs` | Traits for what belongs elsewhere: `Surface` (X01) and `Graphics` (Q01 path/text rasterization) |
| `src/unsupported.rs` | Names reported as `T0 UNSUPPORTED <launch> ca_<what>` |
| `tests/stubs/` | Test-only stubs of Q01 CoreGraphics and the X01 surface (see Stubs) |
| `vectors/scene-v0.json` | Scripted app: setup, explicit basic, keyframe, implicit and group animations, 8 named captures |
| `oracle/oracle.py` | Independent Python model of the same public behaviour, writes expected PNGs and the expected frame list |
| `check.py`, `check.sh` | Gate: fmt, clippy (host and aarch64 no_std), tests, scene clean + `double-commit` negative, grading with `qa/visual/compare.py` |
| `evidence/` | Output of the last `check.sh` run (PNGs, diffs, `verdict.json`, log) |

## Run

From the repository root:

```sh
frameworks/QuartzCore/core/check.sh [OUT]   # default OUT = build/m03-evidence
```

It ends with `CHECK PASS` only if the clean scene presents exactly the oracle's frame ticks,
every capture passes E03 grading, and the `double-commit` build (each transaction committed
twice) is caught by the frame-count check (extra or missing presented ticks).

## Conventions and hypotheses (not yet checked against a Mac)

- Geometry is y-up; `p' = position + T·(p − (bounds.origin + anchorPoint·bounds.size))`.
- Implicit actions: from = value before the transaction, 0.25 s, default timing function.
- `beginTime` 0 resolves to the commit time in layer time.
- Discrete interpolation switches at 0.5; rotation interpolates the decomposed angle (no shortest-path).
- Group opacity composites offscreen; gradients interpolate in premultiplied space over unit coordinates.
- The server presents a frame only when the presentation tree changes (damage non-empty).
- Contents crossfade, shadows, masks, `sublayerTransform`, perspective, cumulative/additive,
  paced/cubic calc modes and non-axial gradients are unsupported and reported.

## Stubs

Test-only, under `tests/stubs/`; the merge waits for the real prerequisites.

- `tests/stubs/graphics.rs`: stands in for Q01 `frameworks/CoreGraphics/2d/` path fill/stroke and text.
- `tests/stubs/surface.rs`: stands in for the X01 `desktop/compositor/` output surface (XRGB8888, records presents).
- Q06 IOSurface is not needed yet (no contents from other processes) and is not stubbed.
