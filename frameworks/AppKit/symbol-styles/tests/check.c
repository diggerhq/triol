/* U10-4-3 host check: vectors for text style sizing, configuration combining
 * and per-layer resolution, then the adapter onto U10-4's renderer.
 * Original code (Apache-2.0). Usage: check vectors.tsv */
#define _POSIX_C_SOURCE 200809L
#include "trstyle.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

static int parse_weight(const char *s, trsym_weight *w) {
    for (int i = 0; i < TRSYM_NWEIGHTS; i++)
        if (!strcmp(s, trsym_weight_name((trsym_weight)i))) { *w = (trsym_weight)i; return 0; }
    return -1;
}
static int parse_scale(const char *s) {
    return !strcmp(s, "small") ? TRSYM_SCALE_SMALL : !strcmp(s, "medium") ? TRSYM_SCALE_MEDIUM
         : !strcmp(s, "large") ? TRSYM_SCALE_LARGE : 0;
}
static const char *scale_name(int s) {
    return s == TRSYM_SCALE_SMALL ? "small" : s == TRSYM_SCALE_MEDIUM ? "medium" : s == TRSYM_SCALE_LARGE ? "large" : "?";
}
static int parse_style(const char *s) {
    for (int i = 0; i < TRSTYLE_NSTYLES; i++)
        if (!strcmp(s, trstyle_text_name((trstyle_text_style)i))) return i;
    return -1;
}
static int parse_colors(char *s, trstyle_rgba *c) {
    int n = 0;
    for (char *t = strtok(s, "|"); t; t = strtok(NULL, "|")) {
        if (n == TRSTYLE_MAX_COLORS || strlen(t) != 8) return -1;
        c[n++] = (trstyle_rgba)strtoul(t, NULL, 16);
    }
    return n;
}

/* Build a configuration from a vector string: one factory per group of
 * tokens, combined left to right with trstyle_apply. */
static int parse_config(const char *src, trstyle_config *out) {
    trstyle_config acc = trstyle_from_size((trsym_config){0, 0, TRSYM_REGULAR, TRSYM_SCALE_DEFAULT});
    if (!strcmp(src, "-")) { *out = acc; return 0; }
    char buf[512];
    snprintf(buf, sizeof buf, "%s", src);
    /* Size tokens collect into one factory call; colour tokens are separate. */
    int have_ts = 0, style = 0, have_pt = 0, have_w = 0, scale = 0;
    double pt = 0;
    trsym_weight w = TRSYM_REGULAR;
    trstyle_config parts[8];
    int np = 0;
    char *save = NULL;
    for (char *t = strtok_r(buf, ",", &save); t; t = strtok_r(NULL, ",", &save)) {
        char *v = strchr(t, '=');
        if (!v) return -1;
        *v++ = 0;
        if (!strcmp(t, "ts")) { if ((style = parse_style(v)) < 0) return -1; have_ts = 1; }
        else if (!strcmp(t, "pt")) { pt = atof(v); have_pt = 1; }
        else if (!strcmp(t, "w")) { if (parse_weight(v, &w)) return -1; have_w = 1; }
        else if (!strcmp(t, "scale")) { if (!(scale = parse_scale(v))) return -1; }
        else if (!strcmp(t, "hc") || !strcmp(t, "pal")) {
            trstyle_rgba c[TRSTYLE_MAX_COLORS];
            char tmp[64];
            snprintf(tmp, sizeof tmp, "%s", v);
            int n = parse_colors(tmp, c);
            if (n < 1 || (t[0] == 'h' && n != 1)) return -1;
            parts[np++] = t[0] == 'h' ? trstyle_hierarchical(c[0]) : trstyle_palette(c, n);
        }
        else if (!strcmp(t, "prefer")) {
            trstyle_mode m = !strcmp(v, "monochrome") ? TRSTYLE_MONOCHROME : !strcmp(v, "hierarchical") ? TRSTYLE_HIERARCHICAL
                           : !strcmp(v, "multicolor") ? TRSTYLE_MULTICOLOR : (trstyle_mode)-1;
            if ((int)m < 0) return -1;
            parts[np++] = trstyle_preferring(m);
        } else return -1;
        if (np >= 7) return -1;
    }
    if (have_ts && (have_pt || have_w)) return -1; /* no such factory */
    if (have_ts) acc = scale ? trstyle_text_scale((trstyle_text_style)style, scale) : trstyle_text((trstyle_text_style)style);
    else if (have_pt) {
        trsym_config s = scale ? trsym_config_point_size_scale(pt, w, scale) : trsym_config_point_size(pt, w);
        if (!have_w) s.set &= ~(unsigned)TRSYM_HAS_WEIGHT; /* pointSize-only spelling in vectors */
        acc = trstyle_from_size(s);
    } else if (scale) acc = trstyle_from_size(trsym_config_scale(scale));
    for (int i = 0; i < np; i++) acc = trstyle_apply(acc, parts[i]);
    *out = acc;
    return 0;
}

static void describe_size(trstyle_config c, char *o, size_t n) {
    trsym_config s = trstyle_resolve_size(c);
    snprintf(o, n, "pt=%g,w=%s,scale=%s", s.point_size, trsym_weight_name(s.weight), scale_name(s.scale));
}

static void describe_config(trstyle_config c, char *o, size_t n) {
    char sz[128];
    describe_size(c, sz, sizeof sz);
    if (!(c.set & TRSTYLE_HAS_RENDERING)) { snprintf(o, n, "%s,mode=-", sz); return; }
    int k = snprintf(o, n, "%s,mode=%s", sz, trstyle_mode_name(c.mode));
    for (int i = 0; i < c.ncolors; i++) k += snprintf(o + k, n - (size_t)k, "%s%08x", i ? "|" : ",c=", (unsigned)c.colors[i]);
}

static void describe_layers(trstyle_mode m, const trstyle_symbol *sym, const trstyle_resolved_layer *L, char *o, size_t n) {
    int k = snprintf(o, n, "%s", trstyle_mode_name(m));
    for (int i = 0; i < sym->nlayers; i++)
        k += snprintf(o + k, n - (size_t)k, ";%s:%08x@%.4f/%.4f,%.4f,%.4f", trstyle_level_name(L[i].level),
                      (unsigned)L[i].color, L[i].opacity, L[i].t.s, L[i].t.tx, L[i].t.ty);
}

/* Compare layer descriptions numerically (expectations may use fewer decimals). */
static int same_layers(const char *got, const char *want) {
    char a[1024], b[1024];
    snprintf(a, sizeof a, "%s", got);
    snprintf(b, sizeof b, "%s", want);
    char *sa, *sb;
    char *x = strtok_r(a, ";", &sa), *y = strtok_r(b, ";", &sb);
    if (!x || !y || strcmp(x, y)) return 0;
    for (;;) {
        x = strtok_r(NULL, ";", &sa);
        y = strtok_r(NULL, ";", &sb);
        if (!x || !y) return !x && !y;
        char lx[16], ly[16];
        unsigned cx, cy;
        double vx[4], vy[4];
        if (sscanf(x, "%15[a-z]:%8x@%lf/%lf,%lf,%lf", lx, &cx, &vx[0], &vx[1], &vx[2], &vx[3]) != 6) return 0;
        if (sscanf(y, "%15[a-z]:%8x@%lf/%lf,%lf,%lf", ly, &cy, &vy[0], &vy[1], &vy[2], &vy[3]) != 6) return 0;
        if (strcmp(lx, ly) || cx != cy) return 0;
        for (int i = 0; i < 4; i++) if (fabs(vx[i] - vy[i]) > 5e-4) return 0;
    }
}

static int parse_symref(const char *src, const trstyle_symbol **sym, trstyle_rgba *tint) {
    char name[128];
    unsigned t;
    if (sscanf(src, "sym=%127[^,],tint=%8x", name, &t) != 2) return -1;
    *sym = trstyle_symbol_lookup(name);
    *tint = t;
    return *sym ? 0 : -1;
}

static void run_vectors(const char *path, int *nv, int *counts) {
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); exit(2); }
    char line[2048];
    int header = 0;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        if (!line[0] || line[0] == '#') continue;
        if (!header) { header = 1; continue; }
        char *col[5];
        int nc = 0;
        char *save = NULL;
        for (char *t = strtok_r(line, "\t", &save); t && nc < 5; t = strtok_r(NULL, "\t", &save)) col[nc++] = t;
        if (nc != 5) { printf("VECTOR_BAD %s\n", line); failures++; continue; }
        const char *name = col[0], *op = col[1];
        char got[1024] = "";
        int ok = 0;
        trstyle_config a, b;
        if (!strcmp(op, "text")) {
            if (parse_config(col[2], &a)) goto bad;
            describe_size(a, got, sizeof got);
            ok = !strcmp(got, col[4]);
            counts[0]++;
        } else if (!strcmp(op, "apply")) {
            if (parse_config(col[2], &a) || parse_config(col[3], &b)) goto bad;
            describe_config(trstyle_apply(a, b), got, sizeof got);
            ok = !strcmp(got, col[4]);
            counts[1]++;
        } else if (!strcmp(op, "layers")) {
            const trstyle_symbol *sym;
            trstyle_rgba tint;
            if (parse_config(col[2], &a) || parse_symref(col[3], &sym, &tint)) goto bad;
            trstyle_resolved_layer L[TRSTYLE_MAX_LAYERS];
            trstyle_mode m = trstyle_resolve_layers(a, sym, tint, L);
            describe_layers(m, sym, L, got, sizeof got);
            ok = same_layers(got, col[4]);
            counts[2]++;
        } else goto bad;
        (*nv)++;
        if (!ok) { printf("VECTOR_FAIL %s got %s\n", name, got); failures++; }
        continue;
    bad:
        printf("VECTOR_BAD %s\n", name);
        failures++;
    }
    fclose(f);
}

/* ---- adapter checks -------------------------------------------------- */

static unsigned px(const unsigned char *p) { return (unsigned)p[0] << 24 | (unsigned)p[1] << 16 | (unsigned)p[2] << 8 | p[3]; }

/* Reference composite at one pixel: source-over of the layers up to `top`,
 * each at its coverage times its resolved opacity, in drawing order. */
static unsigned expect_px(const trstyle_canvas *c, long k, int top) {
    double r = 0, g = 0, b = 0, a = 0;
    for (int j = 0; j <= top; j++) {
        const trstyle_resolved_layer *L = &c->layers[j];
        double la = (L->color & 0xff) / 255.0 * L->opacity * c->cov[j][k] / 255.0;
        r = ((L->color >> 24) & 0xff) / 255.0 * la + r * (1 - la);
        g = ((L->color >> 16) & 0xff) / 255.0 * la + g * (1 - la);
        b = ((L->color >> 8) & 0xff) / 255.0 * la + b * (1 - la);
        a = la + a * (1 - la);
    }
    if (a <= 0) return 0;
    return (unsigned)lround(r / a * 255) << 24 | (unsigned)lround(g / a * 255) << 16 |
           (unsigned)lround(b / a * 255) << 8 | (unsigned)lround(a * 255);
}

static int near(unsigned x, unsigned y) {
    for (int s = 0; s < 32; s += 8)
        if (abs((int)((x >> s) & 0xff) - (int)((y >> s) & 0xff)) > 1) return 0;
    return 1;
}

/* Each layer must be the visible top ink somewhere (at least half coverage,
 * nothing above), and there show its own resolved colour and opacity over
 * whatever is below; every pixel must match the reference composite. */
static int check_canvas(const char *tag, const trstyle_canvas *c, const trstyle_rgba *by_level) {
    int bad = 0;
    long npx = (long)c->width * c->height, mism = 0;
    for (long k = 0; k < npx; k++) {
        unsigned g = px(&c->rgba[k * 4]), want = expect_px(c, k, c->nlayers - 1);
        if (!near(g, want) && !mism++) printf("ADAPTER_PIXEL %s at %ld,%ld want %08x got %08x\n", tag,
                                              k % c->width, k / c->width, want, g);
    }
    if (mism) bad++;
    for (int i = 0; i < c->nlayers; i++) {
        const trstyle_resolved_layer *L = &c->layers[i];
        long top = 0, solid = 0, wrong = 0;
        /* by_level: the test's own expectation per hierarchy level, not the resolver's. */
        trstyle_rgba base = by_level ? by_level[L->level] : L->color;
        unsigned want = (base & 0xffffff00u) | (unsigned)lround((base & 0xff) * L->opacity);
        for (long k = 0; k < npx; k++) {
            if (c->cov[i][k] < 128) continue;
            int above = 0;
            for (int j = i + 1; j < c->nlayers; j++) above |= c->cov[j][k] != 0;
            if (above) continue;
            top++;
            /* Fully covered and opaque, or nothing below: exactly the layer's colour. */
            int below = 0;
            for (int j = 0; j < i; j++) below |= c->cov[j][k] != 0;
            if (c->cov[i][k] == 255 && (!below || (want & 0xff) == 255)) { solid++; if (!near(px(&c->rgba[k * 4]), want)) wrong++; }
        }
        if (!top) { printf("ADAPTER_NO_PIXELS %s layer %d\n", tag, i); bad++; }
        if (wrong) { printf("ADAPTER_COLOR %s layer %d %s want %08x (%ld of %ld px)\n", tag, i,
                            trstyle_level_name(L->level), want, wrong, solid); bad++; }
    }
    return bad;
}

static int adapter_checks(void) {
    int bad = 0, draws = 0;
    const trstyle_symbol *sym = trstyle_symbol_lookup("tirol.checkmark.circle.square");
    const trstyle_rgba pal[3] = {0xff0000ffu, 0x00ff00ffu, 0x0000ffffu};
    struct { const char *tag; trstyle_config c; } modes[] = {
        {"monochrome", trstyle_preferring(TRSTYLE_MONOCHROME)},
        {"hierarchical", trstyle_hierarchical(0xff2d55ffu)},
        {"palette", trstyle_palette(pal, 3)},
        {"multicolor", trstyle_preferring(TRSTYLE_MULTICOLOR)},
    };
    /* Four modes at two sizes and both backings. */
    trstyle_config sizes[] = {trstyle_text(TRSTYLE_BODY), trstyle_text_scale(TRSTYLE_LARGE_TITLE, TRSYM_SCALE_LARGE)};
    for (size_t m = 0; m < 4; m++)
        for (size_t s = 0; s < 2; s++)
            for (int backing = 1; backing <= 2; backing++) {
                trstyle_canvas cv;
                char tag[96];
                snprintf(tag, sizeof tag, "%s/%s@%dx", modes[m].tag, s ? "largeTitle.large" : "body", backing);
                if (trstyle_draw(sym, trstyle_apply(sizes[s], modes[m].c), 0x0a84ffffu, backing, &cv)) {
                    printf("ADAPTER_DRAW_FAILED %s\n", tag); bad++; continue;
                }
                if (cv.mode != (trstyle_mode)m) { printf("ADAPTER_MODE %s got %s\n", tag, trstyle_mode_name(cv.mode)); bad++; }
                const trstyle_rgba tint3[3] = {0x0a84ffffu, 0x0a84ffffu, 0x0a84ffffu};
                bad += check_canvas(tag, &cv, m == TRSTYLE_PALETTE ? pal : m == TRSTYLE_MONOCHROME ? tint3 : NULL);
                if (m == TRSTYLE_PALETTE && s == 1 && backing == 2)
                    printf("adapter palette %s: %dx%d, layer colours %08x %08x %08x\n", tag, cv.width, cv.height,
                           (unsigned)cv.layers[0].color, (unsigned)cv.layers[1].color, (unsigned)cv.layers[2].color);
                trstyle_canvas_free(&cv);
                draws++;
            }
    /* Text style sizing reaches the renderer: every style and scale draws the
     * same canvas as the explicit pointSize:weight:scale: configuration. */
    int scales[] = {TRSYM_SCALE_SMALL, TRSYM_SCALE_MEDIUM, TRSYM_SCALE_LARGE};
    int sized = 0;
    int glyph = trsym_lookup("square.fill");
    for (int st = 0; st < TRSTYLE_NSTYLES; st++)
        for (int k = 0; k < 3; k++) {
            trstyle_canvas cv;
            trsym_bitmap ref;
            trstyle_text_style ts = (trstyle_text_style)st;
            if (trstyle_draw(sym, trstyle_text_scale(ts, scales[k]), 0x000000ffu, 2, &cv)) { bad++; continue; }
            trsym_config e = trsym_config_point_size_scale(trstyle_text_point_size(ts), trstyle_text_weight(ts), scales[k]);
            if (glyph < 0 || trsym_render((size_t)glyph, e, 2, &ref)) { trstyle_canvas_free(&cv); bad++; continue; }
            int same = cv.width == ref.width && cv.height == ref.height && cv.baseline == ref.baseline;
            /* The full-size back layer must match the renderer's own output. */
            for (long p = 0; same && p < (long)ref.width * ref.height; p++) same = cv.cov[0][p] == ref.alpha[p];
            if (!same) { printf("ADAPTER_SIZE %s %s\n", trstyle_text_name(ts), scale_name(scales[k])); bad++; }
            trsym_bitmap_free(&ref);
            trstyle_canvas_free(&cv);
            sized++;
        }
    printf("adapter: %d mode draws, %d text style draws, %d problems\n", draws, sized, bad);
    return bad;
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: %s vectors.tsv\n", argv[0]); return 2; }
    int nv = 0, counts[3] = {0};
    run_vectors(argv[1], &nv, counts);
    printf("vectors: %d checked (%d text, %d apply, %d layers)\n", nv, counts[0], counts[1], counts[2]);
    failures += adapter_checks();
    if (failures) { printf("FAIL %d\n", failures); return 1; }
    return 0;
}
