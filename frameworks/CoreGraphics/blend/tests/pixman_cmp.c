/* Host-only comparison with pixman for the 27 modes it shares (all but
 * PlusDarker). pixman is a comparison tool: not vendored, not linked into
 * the library. Two pixman paths:
 *   float   PIXMAN_rgba_float images; pixman's float combiners evaluate the
 *           PDF formulas directly. Pass: |ours - pixman * 255| <= 1.
 *   8-bit   PIXMAN_a8b8g8r8 (bytes R, G, B, A on little-endian), pixman's
 *           integer combiners. Reported (max byte difference), not gated:
 *           pixman's own 8-bit blend-mode arithmetic rounds intermediates.
 * Grid: alpha pairs from ALPHAS, every premultiplied s <= sa and d <= da
 * (channels as in grid.c), global alpha 255 and 128 (pixman: solid a8 mask;
 * its unified combiners apply the mask to the source first, which is our
 * model at full coverage). Coverage is not compared: pixman's mask is not a
 * clip lerp for non-linear operators (e.g. SRC with a mask clears). */
#include <pixman.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cgblend.h"

static const int ALPHAS[] = {0, 1, 37, 128, 200, 254, 255};
#define NA (int)(sizeof ALPHAS / sizeof *ALPHAS)

static const pixman_op_t OPS[CGB_MODE_COUNT] = {
    PIXMAN_OP_OVER, PIXMAN_OP_MULTIPLY, PIXMAN_OP_SCREEN, PIXMAN_OP_OVERLAY, PIXMAN_OP_DARKEN,
    PIXMAN_OP_LIGHTEN, PIXMAN_OP_COLOR_DODGE, PIXMAN_OP_COLOR_BURN, PIXMAN_OP_SOFT_LIGHT,
    PIXMAN_OP_HARD_LIGHT, PIXMAN_OP_DIFFERENCE, PIXMAN_OP_EXCLUSION, PIXMAN_OP_HSL_HUE,
    PIXMAN_OP_HSL_SATURATION, PIXMAN_OP_HSL_COLOR, PIXMAN_OP_HSL_LUMINOSITY, PIXMAN_OP_CLEAR,
    PIXMAN_OP_SRC, PIXMAN_OP_IN, PIXMAN_OP_OUT, PIXMAN_OP_ATOP, PIXMAN_OP_OVER_REVERSE,
    PIXMAN_OP_IN_REVERSE, PIXMAN_OP_OUT_REVERSE, PIXMAN_OP_ATOP_REVERSE, PIXMAN_OP_XOR,
    (pixman_op_t)-1 /* PlusDarker: no pixman operator */, PIXMAN_OP_ADD,
};

static void fill(uint8_t p[4], int v, int a) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(a - v); p[2] = (uint8_t)((7 * v) % (a + 1)); p[3] = (uint8_t)a;
}

int main(int argc, char **argv) {
    /* build the pixel pairs once */
    size_t n = 0;
    for (int ia = 0; ia < NA; ia++)
        for (int ib = 0; ib < NA; ib++) n += (size_t)(ALPHAS[ia] + 1) * (size_t)(ALPHAS[ib] + 1);
    uint8_t *src = malloc(n * 4), *dst = malloc(n * 4), *ours = malloc(n * 4), *p8 = malloc(n * 4);
    float *sf = malloc(n * 16), *df = malloc(n * 16);
    /* pixman regions use 16-bit coordinates: lay the pixels out in rows of W */
    const int W = 1024;
    const int H = (int)((n + W - 1) / W);
    n = (size_t)W * (size_t)H; /* padding pixels are transparent black */
    src = realloc(src, n * 4); dst = realloc(dst, n * 4); ours = realloc(ours, n * 4); p8 = realloc(p8, n * 4);
    sf = realloc(sf, n * 16); df = realloc(df, n * 16);
    memset(src, 0, n * 4); memset(dst, 0, n * 4);
    size_t k = 0;
    for (int ia = 0; ia < NA; ia++)
        for (int ib = 0; ib < NA; ib++)
            for (int s = 0; s <= ALPHAS[ia]; s++)
                for (int d = 0; d <= ALPHAS[ib]; d++, k++) {
                    fill(src + 4 * k, s, ALPHAS[ia]);
                    fill(dst + 4 * k, d, ALPHAS[ib]);
                }
    for (size_t i = 0; i < n * 4; i++) sf[i] = src[i] / 255.0f;
    pixman_image_t *s8 = pixman_image_create_bits(PIXMAN_a8b8g8r8, W, H, (uint32_t *)(void *)src, W * 4);
    pixman_image_t *sF = pixman_image_create_bits(PIXMAN_rgba_float, W, H, (uint32_t *)(void *)sf, W * 16);
    FILE *js = argc > 1 ? fopen(argv[1], "w") : NULL;
    if (js) fprintf(js, "{\n \"v\": 0,\n \"pixman\": \"%s\",\n \"pixels_per_case\": %zu,\n \"modes\": [\n", pixman_version_string(), n);
    int fails = 0, first = 1;
    printf("pixman %s, %zu pixel pairs per mode and alpha\n", pixman_version_string(), n);
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        if ((int)OPS[m] < 0) { printf("%-16s SKIP (no pixman operator)\n", cgb_mode_name((cgb_mode)m)); continue; }
        double maxf = 0;
        int max8 = 0;
        long long over1 = 0;
        for (int ga = 255; ga >= 128; ga -= 127) {
            pixman_color_t mc = {0, 0, 0, (uint16_t)(ga * 257)};
            pixman_image_t *mask = ga == 255 ? NULL : pixman_image_create_solid_fill(&mc);
            memcpy(ours, dst, n * 4);
            memcpy(p8, dst, n * 4);
            for (size_t i = 0; i < n * 4; i++) df[i] = dst[i] / 255.0f;
            cgb_span((cgb_mode)m, ours, src, 1, NULL, (uint8_t)ga, n);
            pixman_image_t *d8 = pixman_image_create_bits(PIXMAN_a8b8g8r8, W, H, (uint32_t *)(void *)p8, W * 4);
            pixman_image_t *dF = pixman_image_create_bits(PIXMAN_rgba_float, W, H, (uint32_t *)(void *)df, W * 16);
            pixman_image_composite32(OPS[m], s8, mask, d8, 0, 0, 0, 0, 0, 0, W, H);
            pixman_image_composite32(OPS[m], sF, mask, dF, 0, 0, 0, 0, 0, 0, W, H);
            for (size_t i = 0; i < n * 4; i++) {
                double e = ours[i] - df[i] * 255.0;
                if (e < 0) e = -e;
                if (e > maxf) maxf = e;
                if (e > 1.0 + 1e-4) over1++;
                int e8 = ours[i] - p8[i];
                if (e8 < 0) e8 = -e8;
                if (e8 > max8) max8 = e8;
            }
            pixman_image_unref(d8);
            pixman_image_unref(dF);
            if (mask) pixman_image_unref(mask);
        }
        int ok = over1 == 0;
        fails += !ok;
        printf("%-16s %s float_max=%.4f float_over_1=%lld int8_max=%d\n", cgb_mode_name((cgb_mode)m),
               ok ? "PASS" : "FAIL", maxf, over1, max8);
        if (js) {
            fprintf(js, "%s  {\"mode\": %d, \"name\": \"%s\", \"pass\": %s, \"float_max_err\": %.4f, \"float_over_one\": %lld, \"int8_max_diff\": %d}",
                    first ? "" : ",\n", m, cgb_mode_name((cgb_mode)m), ok ? "true" : "false", maxf, over1, max8);
            first = 0;
        }
    }
    if (js) { fprintf(js, "\n ],\n \"failed_modes\": %d\n}\n", fails); fclose(js); }
    printf("pixman: %d/27 shared modes pass (float path, 1/255)\n", 27 - fails);
    pixman_image_unref(s8);
    pixman_image_unref(sF);
    free(src); free(dst); free(ours); free(p8); free(sf); free(df);
    return fails ? 1 : 0;
}
