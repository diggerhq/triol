# CoreGraphics blend: fixed-point span compositor (Q01-2)

Standalone C11 library that composites premultiplied RGBA8 spans for all 28
`CGBlendMode`s, with coverage, global alpha and transparency layers, in
integer arithmetic. It is meant to replace Q01's per-pixel double compositor
(`frameworks/CoreGraphics/2d/src/context.c`, `blend()` + `paint()`): Q01 calls
`cgb_span` for every span it fills. Freestanding: only `<stdint.h>` and
`<stddef.h>`, no allocation, no libc calls.

```sh
frameworks/CoreGraphics/blend/check.sh           # full gate (about 1 minute)
frameworks/CoreGraphics/blend/check.sh --bench   # also rewrites evidence/bench.json
```

Needs a C11 compiler and Bash. Optional: `pkg-config` + pixman
(host comparison), clang (freestanding AArch64 NEON compile).

## Model

For each pixel, with S and D normalised premultiplied colours:

    D' = D + (B(S * alpha, D) - D) * coverage

This is Q01's model: shape and clip bound every mode, including Copy, Clear
and the Porter-Duff ones. B follows ISO 32000-2:2020 §11.3 (separable modes
with the PDF 2.0 ColorDodge/ColorBurn endpoint rules, non-separable
Lum/ClipColor/SetLum/SetSat), the Porter-Duff operators, and Q01's
PlusLighter (saturating add) and PlusDarker
(`Ra = min(1, Sa + Da)`, `Rc = max(0, Ra - ((Sa - Sc) + (Da - Dc)))`).

## Arithmetic

All values are promoted to scale Q = 255²: `S = src * alpha` (exact, the
global alpha never rounds the source), `D = dst * 255`. The blend result is an
integer numerator in scale Q², the coverage lerp adds a factor 255, and each
byte is rounded once, to nearest (Q² is odd, so no ties). Porter-Duff,
separable products and the Plus modes are exact; ColorDodge, ColorBurn and
SoftLight use one rounded division; the SoftLight high branch and HSL modes
unpremultiply into 2^-24 fixed point. Every intermediate fits in signed 64
bits (bounds in `src/cgblend.c`).

SIMD (SSE2 on x86-64, NEON on AArch64) covers Normal with full coverage and
alpha 255, the common fill and blit case, and gives the same bytes as the
scalar path (`tests/simd.c`, all 256³ (s, sa, d) triples).

## API (`include/cgblend.h`)

| Call | Does |
|---|---|
| `cgb_span(mode, dst, src, src_step, coverage, alpha, n)` | n pixels; `src_step` 0 = solid colour; `coverage` NULL = full |
| `cgb_pixel(mode, out, src, dst, alpha, coverage)` | one pixel, same arithmetic |
| `cgb_layer_begin(layer)` | clear a caller-owned layer to transparent |
| `cgb_layer_end(dst, x, y, layer, mode, alpha, clip, clip_stride)` | composite the group onto dst at (x, y), clipped to dst |
| `cgb_simd(enable)` | force scalar (0) or allow SIMD; returns whether SIMD is built in |

## Tests and evidence

| Test | Checks | Evidence |
|---|---|---|
| `tests/grid.c` | every mode against the double oracle `tests/ref.c`: alpha pairs from {0,1,2,37,128,200,254,255}², every premultiplied s ≤ sa and d ≤ da, global alpha {255,128,7} × coverage {255,100}, plus 2M random pixels per mode; pass = within 1/255 | `evidence/grid.json` |
| `tests/vectors.c` | 32 frozen oracle vectors per mode, `vectors/modes.jsonl`; the oracle must regenerate the same bytes | sha256 in check log |
| mutants (`-DCGB_MUTANT=1..3`) | Overlay/HardLight operands swapped; blend on premultiplied values as if straight; PlusDarker as PlusLighter. Each must fail exactly its named modes in both vectors and grid | `evidence/negative.json` |
| `tests/simd.c` | SIMD bytes == scalar bytes | check log |
| `tests/layer.c` | begin clears; group vs direct drawing (with a control that fails); `layer_end` at an offset partly outside dst equals per-pixel compositing and leaves stride padding alone; nested scene against double groups | check log |
| `tests/pixman_cmp.c` | 27 modes shared with pixman (all but PlusDarker), float path within 1/255; pixman's 8-bit path reported | `evidence/pixman.json` |
| `tests/bench.c` | 512×512, every mode, against the double compositor | `evidence/bench.json` |

## Limits

- The oracle and the library implement the same published formulas; neither
  is a Mac capture. Matching real CoreGraphics bytes (in particular
  PlusDarker, PlusLighter, and whether CG lerps by coverage for
  non-separable modes) needs a Mac-graded run.
- `global alpha` is 8-bit (`CGContextSetAlpha(0.5)` becomes 128).
- Only premultiplied RGBA8. Q01's other formats convert at the edge.
- ColorDodge, ColorBurn, SoftLight and the HSL modes run at about the speed of
  the double path (integer division per channel); SIMD covers Normal only.
