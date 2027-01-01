/* Tirol CoreGraphics blend: fixed-point span compositor (Q01-2).
 * Original code. Freestanding: needs only <stdint.h> and <stddef.h>.
 *
 * Pixels are premultiplied RGBA8, bytes R, G, B, A in memory (colour <= alpha).
 * For every pixel the result is
 *
 *     D' = D + (B(S * alpha, D) - D) * coverage
 *
 * where S and D are normalised premultiplied colours, alpha and coverage are
 * in [0, 255] / 255, and B is the blend mode. This is the model Q01's
 * double-precision compositor uses (shape and clip bound every mode,
 * including Copy, Clear and the Porter-Duff ones). S * alpha is kept exact
 * (16-bit) and the whole expression is rounded once, to nearest, at the end.
 *
 * Separable and non-separable modes follow ISO 32000-2 section 11.3.5
 * (PDF 2.0 ColorDodge/ColorBurn endpoint rules). PlusLighter is a saturating
 * add of premultiplied channels; PlusDarker is
 *     Ra = min(1, Sa + Da), Rc = max(0, Ra - ((Sa - Sc) + (Da - Dc))).
 * Both follow Q01's definitions and are Mac-graded unknowns. */
#ifndef TIROL_CGBLEND_H
#define TIROL_CGBLEND_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Values equal CoreGraphics' public CGBlendMode numbering. */
typedef enum cgb_mode {
    CGB_NORMAL = 0, CGB_MULTIPLY, CGB_SCREEN, CGB_OVERLAY, CGB_DARKEN,
    CGB_LIGHTEN, CGB_COLOR_DODGE, CGB_COLOR_BURN, CGB_SOFT_LIGHT,
    CGB_HARD_LIGHT, CGB_DIFFERENCE, CGB_EXCLUSION, CGB_HUE, CGB_SATURATION,
    CGB_COLOR, CGB_LUMINOSITY, CGB_CLEAR, CGB_COPY, CGB_SOURCE_IN,
    CGB_SOURCE_OUT, CGB_SOURCE_ATOP, CGB_DESTINATION_OVER,
    CGB_DESTINATION_IN, CGB_DESTINATION_OUT, CGB_DESTINATION_ATOP, CGB_XOR,
    CGB_PLUS_DARKER, CGB_PLUS_LIGHTER,
    CGB_MODE_COUNT
} cgb_mode;

/* Composite n pixels into dst.
 *   src       n pixels, or one pixel when src_step is 0 (solid colour)
 *   src_step  1 (per-pixel source) or 0 (solid)
 *   coverage  n bytes of shape x clip coverage, or NULL for full coverage
 *   alpha     global alpha, 255 = opaque
 * Returns 0, or -1 for an unknown mode or src_step (dst untouched).
 * dst may alias src only exactly (same pointer, src_step 1). */
int cgb_span(cgb_mode mode, uint8_t *dst, const uint8_t *src, int src_step,
             const uint8_t *coverage, uint8_t alpha, size_t n);

/* One pixel; same arithmetic as cgb_span. */
void cgb_pixel(cgb_mode mode, uint8_t out[4], const uint8_t src[4],
               const uint8_t dst[4], uint8_t alpha, uint8_t coverage);

/* A rectangle of premultiplied RGBA8 pixels; stride in bytes. */
typedef struct cgb_surface {
    uint8_t *px;
    uint32_t width, height;
    size_t stride;
} cgb_surface;

/* Transparency layer (group). The caller owns the storage: layer->px must
 * hold height rows of stride bytes. Begin clears it to transparent black;
 * drawing into the layer uses cgb_span on its rows as on any surface; end
 * composites the whole group onto dst at (x, y) with the mode and alpha in
 * force when the layer began, through an optional clip mask (clip_stride
 * bytes per row, the same size as the layer, NULL = unclipped). The part of
 * the layer outside dst is ignored. Nested layers are plain recursion. */
void cgb_layer_begin(cgb_surface *layer);
int cgb_layer_end(cgb_surface *dst, int32_t x, int32_t y,
                  const cgb_surface *layer, cgb_mode mode, uint8_t alpha,
                  const uint8_t *clip, size_t clip_stride);

/* SIMD path (SSE2 on x86-64, NEON on AArch64) for Normal with a per-pixel
 * or solid source, full coverage and alpha 255. It gives the same bytes as
 * the scalar path (checked exhaustively). Enabled by default when built in;
 * pass 0 to force scalar. Returns whether a SIMD path is compiled in. */
int cgb_simd(int enable);

const char *cgb_mode_name(cgb_mode mode);

#ifdef __cplusplus
}
#endif
#endif
