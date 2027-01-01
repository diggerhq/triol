/* Transparency-layer (group) tests.
 *  1 begin clears the layer to transparent black
 *  2 group semantics: two overlapping opaque rects in a layer composited at
 *    alpha 128 give one uniform tint; drawn directly at alpha 128 the overlap
 *    is darker (control that the check can fail)
 *  3 end == per-pixel cgb_pixel through a clip at an offset partly outside
 *    dst; bytes outside dst's rows (stride padding) untouched
 *  4 nested scene (layer in layer, several modes) against the same scene in
 *    double precision with ref_blend; reports the max error, gate 2/255
 *    (8-bit layer storage rounds once per level)
 * Exit 0 iff all pass. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cgblend.h"
#include "ref.h"

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL " __VA_ARGS__); printf("\n"); } } while (0)

enum { W = 64, H = 48, PAD = 16 };

static void rect(cgb_surface *s, int x0, int y0, int x1, int y1, cgb_mode m, const uint8_t c[4], uint8_t a) {
    for (int y = y0; y < y1; y++) cgb_span(m, s->px + (size_t)y * s->stride + (size_t)x0 * 4, c, 0, NULL, a, (size_t)(x1 - x0));
}

/* ---- double mirror of the scene ---- */
typedef struct { double *px; int w, h; } dsurf;
static void drect(dsurf *s, int x0, int y0, int x1, int y1, int m, const uint8_t c[4], uint8_t a, const uint8_t *cov) {
    for (int y = y0; y < y1; y++)
        for (int x = x0; x < x1; x++) {
            double sp[4], *d = s->px + ((size_t)y * s->w + x) * 4;
            for (int i = 0; i < 4; i++) sp[i] = c[i] / 255.0 * (a / 255.0);
            ref_blend(m, sp, d, cov ? cov[y * W + x] / 255.0 : 1.0, d);
        }
}
static void dend(dsurf *dst, const dsurf *l, int m, uint8_t a, const uint8_t *clip) {
    for (int y = 0; y < l->h; y++)
        for (int x = 0; x < l->w; x++) {
            double sp[4], *d = dst->px + ((size_t)y * dst->w + x) * 4;
            for (int i = 0; i < 4; i++) sp[i] = l->px[((size_t)y * l->w + x) * 4 + i] * (a / 255.0);
            ref_blend(m, sp, d, clip ? clip[y * W + x] / 255.0 : 1.0, d);
        }
}

int main(void) {
    size_t stride = (W + PAD) * 4;
    uint8_t *buf = malloc(stride * H), *lbuf = malloc(stride * H), *l2buf = malloc(stride * H), *clip = malloc(W * H);
    cgb_surface dst = {buf, W, H, stride}, L = {lbuf, W, H, stride}, L2 = {l2buf, W, H, stride};

    /* 1 */
    memset(lbuf, 0xAB, stride * H);
    cgb_layer_begin(&L);
    int nz = 0;
    for (int y = 0; y < H; y++) for (int x = 0; x < W * 4; x++) nz += lbuf[(size_t)y * stride + x] != 0;
    CHECK(nz == 0, "begin left %d non-zero bytes", nz);
    CHECK(lbuf[W * 4] == 0xAB, "begin wrote into stride padding");

    /* 2 */
    const uint8_t white[4] = {255, 255, 255, 255}, red[4] = {255, 0, 0, 255};
    rect(&dst, 0, 0, W, H, CGB_COPY, white, 255);
    cgb_layer_begin(&L);
    rect(&L, 4, 4, 30, 30, CGB_NORMAL, red, 255);
    rect(&L, 20, 20, 44, 44, CGB_NORMAL, red, 255);
    cgb_layer_end(&dst, 0, 0, &L, CGB_NORMAL, 128, NULL, 0);
    const uint8_t *one = buf + 10 * stride + 10 * 4, *both = buf + 25 * stride + 25 * 4;
    CHECK(memcmp(one, both, 4) == 0, "group: overlap (%d,%d,%d) != single (%d,%d,%d)", both[0], both[1], both[2], one[0], one[1], one[2]);
    CHECK(one[1] == 127, "group tint g=%d, want 127", one[1]);
    rect(&dst, 0, 0, W, H, CGB_COPY, white, 255);
    rect(&dst, 4, 4, 30, 30, CGB_NORMAL, red, 128);
    rect(&dst, 20, 20, 44, 44, CGB_NORMAL, red, 128);
    CHECK(memcmp(one, both, 4) != 0, "control: direct drawing should darken the overlap");

    /* 3 */
    for (size_t i = 0; i < stride * H; i++) { buf[i] = (uint8_t)(i * 7); lbuf[i] = 0; }
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++) {
            uint8_t *p = buf + (size_t)y * stride + (size_t)x * 4;
            p[3] = (uint8_t)(x * 4 + y); for (int i = 0; i < 3; i++) if (p[i] > p[3]) p[i] = p[3];
            uint8_t *q = lbuf + (size_t)y * stride + (size_t)x * 4;
            q[3] = (uint8_t)(255 - x * 3); q[0] = (uint8_t)(q[3] * y / H); q[1] = (uint8_t)(q[3] / 2); q[2] = (uint8_t)(q[3] * x / W);
            clip[y * W + x] = (uint8_t)((x * 13 + y * 5) & 255);
        }
    uint8_t *before = malloc(stride * H);
    memcpy(before, buf, stride * H);
    const int ox = -5, oy = 7;
    cgb_layer_end(&dst, ox, oy, &L, CGB_SOFT_LIGHT, 200, clip, W);
    int bad = 0;
    for (int y = 0; y < H; y++)
        for (int x = 0; x < (int)(stride / 4); x++) {
            const uint8_t *o = buf + (size_t)y * stride + (size_t)x * 4, *b = before + (size_t)y * stride + (size_t)x * 4;
            int lx = x - ox, ly = y - oy;
            uint8_t want[4];
            memcpy(want, b, 4);
            if (x < W && lx >= 0 && lx < W && ly >= 0 && ly < H)
                cgb_pixel(CGB_SOFT_LIGHT, want, lbuf + (size_t)ly * stride + (size_t)lx * 4, b, 200, clip[ly * W + lx]);
            bad += memcmp(o, want, 4) != 0;
        }
    CHECK(bad == 0, "layer_end at offset: %d pixels differ from cgb_pixel", bad);
    free(before);

    /* 4: nested scene */
    double *dd = calloc((size_t)W * H * 4, sizeof(double)), *dl = calloc((size_t)W * H * 4, sizeof(double)),
           *dl2 = calloc((size_t)W * H * 4, sizeof(double));
    dsurf DD = {dd, W, H}, DL = {dl, W, H}, DL2 = {dl2, W, H};
    uint8_t *ramp = malloc(W * H);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) ramp[y * W + x] = (uint8_t)(x * 255 / (W - 1));
    const uint8_t bg[4] = {40, 120, 200, 255}, c1[4] = {180, 20, 60, 200}, c2[4] = {10, 150, 90, 160},
                  c3[4] = {250, 240, 10, 255}, c4[4] = {0, 60, 120, 128};
    /* integer */
    rect(&dst, 0, 0, W, H, CGB_COPY, bg, 255);
    cgb_layer_begin(&L);
    rect(&L, 2, 2, 50, 40, CGB_NORMAL, c1, 255);
    for (int y = 10; y < 46; y++) cgb_span(CGB_SCREEN, lbuf + (size_t)y * stride + 40, c2, 0, ramp + y * W + 10, 230, 50);
    cgb_layer_begin(&L2);
    rect(&L2, 20, 5, 60, 30, CGB_NORMAL, c3, 180);
    rect(&L2, 30, 15, 64, 48, CGB_XOR, c4, 255);
    cgb_layer_end(&L, 0, 0, &L2, CGB_OVERLAY, 160, NULL, 0);
    cgb_layer_end(&dst, 0, 0, &L, CGB_MULTIPLY, 200, ramp, W);
    /* double */
    drect(&DD, 0, 0, W, H, CGB_COPY, bg, 255, NULL);
    drect(&DL, 2, 2, 50, 40, CGB_NORMAL, c1, 255, NULL);
    for (int y = 10; y < 46; y++)
        for (int x = 10; x < 60; x++) {
            double sp[4], *d = dl + ((size_t)y * W + x) * 4;
            for (int i = 0; i < 4; i++) sp[i] = c2[i] / 255.0 * (230 / 255.0);
            ref_blend(CGB_SCREEN, sp, d, ramp[y * W + x] / 255.0, d);
        }
    drect(&DL2, 20, 5, 60, 30, CGB_NORMAL, c3, 180, NULL);
    drect(&DL2, 30, 15, 64, 48, CGB_XOR, c4, 255, NULL);
    dend(&DL, &DL2, CGB_OVERLAY, 160, NULL);
    dend(&DD, &DL, CGB_MULTIPLY, 200, ramp);
    double maxe = 0;
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            for (int i = 0; i < 4; i++) {
                double e = buf[(size_t)y * stride + (size_t)x * 4 + i] - dd[((size_t)y * W + x) * 4 + i] * 255.0;
                if (e < 0) e = -e;
                if (e > maxe) maxe = e;
            }
    printf("layer: nested scene max error %.4f/255 against double groups\n", maxe);
    CHECK(maxe <= 2.0, "nested scene error %.4f > 2", maxe);

    printf("layer: %s\n", fails ? "FAIL" : "PASS");
    free(buf); free(lbuf); free(l2buf); free(clip); free(dd); free(dl); free(dl2); free(ramp);
    (void)L2;
    return fails ? 1 : 0;
}
