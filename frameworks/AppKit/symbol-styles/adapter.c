/* U10-4-3 adapter: draws a resolved layered symbol through U10-4's
 * trsym_render and composites the layers. Original code (Apache-2.0). */
#include "trstyle.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

void trstyle_canvas_free(trstyle_canvas *c) {
    if (!c) return;
    free(c->rgba);
    for (int i = 0; i < TRSTYLE_MAX_LAYERS; i++) free(c->cov[i]);
    memset(c, 0, sizeof *c);
}

static double ch(trstyle_rgba c, int shift) { return ((c >> shift) & 0xff) / 255.0; }

int trstyle_draw(const trstyle_symbol *sym, trstyle_config c, trstyle_rgba tint,
                 int backing, trstyle_canvas *out) {
    if (!sym || !out || sym->nlayers < 1 || sym->nlayers > TRSTYLE_MAX_LAYERS) return -1;
    memset(out, 0, sizeof *out);
    trsym_config size = trstyle_resolve_size(c);
    out->mode = trstyle_resolve_layers(c, sym, tint, out->layers);
    out->nlayers = sym->nlayers;

    /* The canvas is the full symbol's square: what U10-4 renders at scale 1. */
    int first = trsym_lookup(sym->layers[0].glyph);
    trsym_bitmap full;
    if (first < 0 || trsym_render((size_t)first, size, backing, &full)) return -1;
    int W = full.width, H = full.height;
    out->width = W;
    out->height = H;
    out->baseline = full.baseline;
    trsym_bitmap_free(&full);

    /* Accumulate in float, non-premultiplied output at the end. */
    double *acc = calloc((size_t)W * H * 4, sizeof *acc); /* premultiplied r,g,b,a */
    out->rgba = calloc((size_t)W * H * 4, 1);
    if (!acc || !out->rgba) goto fail;

    for (int i = 0; i < sym->nlayers; i++) {
        const trstyle_resolved_layer *L = &out->layers[i];
        int g = trsym_lookup(sym->layers[i].glyph);
        if (g < 0) goto fail;
        trsym_config lc = size;
        lc.point_size = size.point_size * L->t.s;
        trsym_bitmap b;
        if (trsym_render((size_t)g, lc, backing, &b)) goto fail;
        out->cov[i] = calloc((size_t)W * H, 1);
        if (!out->cov[i]) { trsym_bitmap_free(&b); goto fail; }
        /* Centre the layer, then move it by (tx, ty) ems of the canvas. */
        long ox = lround((W - b.width) / 2.0 + L->t.tx * W);
        long oy = lround((H - b.height) / 2.0 + L->t.ty * H);
        double cr = ch(L->color, 24), cg = ch(L->color, 16), cb = ch(L->color, 8);
        double ca = ch(L->color, 0) * L->opacity;
        for (int y = 0; y < b.height; y++) {
            long Y = oy + y;
            if (Y < 0 || Y >= H) continue;
            for (int x = 0; x < b.width; x++) {
                long X = ox + x;
                if (X < 0 || X >= W) continue;
                unsigned char cv = b.alpha[y * b.width + x];
                out->cov[i][Y * W + X] = cv;
                double a = ca * cv / 255.0;
                double *p = &acc[(Y * W + X) * 4];
                p[0] = cr * a + p[0] * (1 - a);
                p[1] = cg * a + p[1] * (1 - a);
                p[2] = cb * a + p[2] * (1 - a);
                p[3] = a + p[3] * (1 - a);
            }
        }
        trsym_bitmap_free(&b);
    }
    for (long k = 0; k < (long)W * H; k++) {
        double *p = &acc[k * 4];
        unsigned char *q = &out->rgba[k * 4];
        if (p[3] > 0) {
            for (int j = 0; j < 3; j++) q[j] = (unsigned char)lround(fmin(1, p[j] / p[3]) * 255);
            q[3] = (unsigned char)lround(p[3] * 255);
        }
    }
    free(acc);
    return 0;
fail:
    free(acc);
    trstyle_canvas_free(out);
    return -1;
}
