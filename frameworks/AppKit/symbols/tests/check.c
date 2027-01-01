/* U10-4 host check: names, configuration vectors, metric checks and frozen
 * hashes for every symbol. Original code (Apache-2.0).
 *
 * check NAMES.tsv VECTORS.tsv HASHES.tsv [--write-hashes] [--sheet OUT.pgm]
 * Prints one line per failure with a code and the symbol or vector name,
 * exits 1 on any failure. */
#include "trsym.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define FAIL(...) (printf(__VA_ARGS__), putchar('\n'), failures++)

/* ---- SHA-256 (FIPS 180-4) ------------------------------------------- */
typedef struct {
    uint32_t h[8];
    uint64_t len;
    unsigned char buf[64];
    size_t n;
} sha256;

static const uint32_t K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};
#define ROR(x, n) (((x) >> (n)) | ((x) << (32 - (n))))

static void sha_block(sha256 *s, const unsigned char *p) {
    uint32_t w[64], a[8];
    for (int i = 0; i < 16; i++)
        w[i] = (uint32_t)p[4 * i] << 24 | (uint32_t)p[4 * i + 1] << 16 | (uint32_t)p[4 * i + 2] << 8 | p[4 * i + 3];
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = ROR(w[i - 15], 7) ^ ROR(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = ROR(w[i - 2], 17) ^ ROR(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    memcpy(a, s->h, sizeof a);
    for (int i = 0; i < 64; i++) {
        uint32_t t1 = a[7] + (ROR(a[4], 6) ^ ROR(a[4], 11) ^ ROR(a[4], 25)) + ((a[4] & a[5]) ^ (~a[4] & a[6])) + K[i] + w[i];
        uint32_t t2 = (ROR(a[0], 2) ^ ROR(a[0], 13) ^ ROR(a[0], 22)) + ((a[0] & a[1]) ^ (a[0] & a[2]) ^ (a[1] & a[2]));
        memmove(a + 1, a, 7 * sizeof *a);
        a[4] += t1;
        a[0] = t1 + t2;
    }
    for (int i = 0; i < 8; i++) s->h[i] += a[i];
}

static void sha_init(sha256 *s) {
    static const uint32_t h0[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                   0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    memcpy(s->h, h0, sizeof h0);
    s->len = 0, s->n = 0;
}

static void sha_update(sha256 *s, const void *data, size_t len) {
    const unsigned char *p = data;
    s->len += len;
    while (len--) {
        s->buf[s->n++] = *p++;
        if (s->n == 64) sha_block(s, s->buf), s->n = 0;
    }
}

static void sha_hex(sha256 *s, char out[65]) {
    uint64_t bits = s->len * 8;
    unsigned char pad = 0x80, z = 0, l[8];
    sha_update(s, &pad, 1);
    while (s->n != 56) sha_update(s, &z, 1);
    for (int i = 0; i < 8; i++) l[i] = (unsigned char)(bits >> (56 - 8 * i));
    sha_update(s, l, 8);
    for (int i = 0; i < 8; i++) sprintf(out + 8 * i, "%08x", s->h[i]);
}

static void sha_u32(sha256 *s, uint32_t v) {
    unsigned char b[4] = {(unsigned char)v, (unsigned char)(v >> 8), (unsigned char)(v >> 16), (unsigned char)(v >> 24)};
    sha_update(s, b, 4);
}

/* ---- helpers -------------------------------------------------------- */

static char *slurp(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *b = malloc((size_t)n + 1);
    if (b && fread(b, 1, (size_t)n, f) != (size_t)n) n = 0;
    if (b) b[n] = 0;
    fclose(f);
    return b;
}

/* Next line of a buffer, split in place (NULL at end). */
static char *next_line(char **cur) {
    char *p = *cur;
    while (*p == '\n') p++;
    if (!*p) return NULL;
    char *e = strchr(p, '\n');
    if (e) *e = 0, *cur = e + 1;
    else *cur = p + strlen(p);
    return p;
}

/* Split a line at tabs in place; returns field count. */
static int fields(char *line, char **f, int max) {
    int n = 0;
    f[n++] = line;
    for (char *p = line; *p && n < max; p++)
        if (*p == '\t') *p = 0, f[n++] = p + 1;
    return n;
}

static int weight_by_name(const char *s) {
    for (int i = 0; i < TRSYM_NWEIGHTS; i++)
        if (strcmp(trsym_weight_name((trsym_weight)i), s) == 0) return i;
    return -1;
}

static int parse_config(const char *spec, trsym_config *c) {
    memset(c, 0, sizeof *c);
    c->weight = TRSYM_REGULAR;
    c->scale = TRSYM_SCALE_DEFAULT;
    if (strcmp(spec, "-") == 0) return 0;
    char buf[256];
    snprintf(buf, sizeof buf, "%s", spec);
    for (char *t = strtok(buf, ","); t; t = strtok(NULL, ",")) {
        if (strncmp(t, "pt=", 3) == 0) c->set |= TRSYM_HAS_POINT_SIZE, c->point_size = atof(t + 3);
        else if (strncmp(t, "w=", 2) == 0) {
            int w = weight_by_name(t + 2);
            if (w < 0) return -1;
            c->set |= TRSYM_HAS_WEIGHT, c->weight = (trsym_weight)w;
        } else if (strncmp(t, "scale=", 6) == 0) {
            const char *v = t + 6;
            c->set |= TRSYM_HAS_SCALE;
            c->scale = !strcmp(v, "small") ? TRSYM_SCALE_SMALL : !strcmp(v, "medium") ? TRSYM_SCALE_MEDIUM
                     : !strcmp(v, "large") ? TRSYM_SCALE_LARGE : 0;
            if (!c->scale) return -1;
        } else return -1;
    }
    return 0;
}

static int same_config(trsym_config a, trsym_config b) {
    if (a.set != b.set) return 0;
    if ((a.set & TRSYM_HAS_POINT_SIZE) && a.point_size != b.point_size) return 0;
    if ((a.set & TRSYM_HAS_WEIGHT) && a.weight != b.weight) return 0;
    if ((a.set & TRSYM_HAS_SCALE) && a.scale != b.scale) return 0;
    return 1;
}

/* ---- checks --------------------------------------------------------- */

static const char *const u10_original[] = {
    "checkmark", "xmark", "plus", "minus", "chevron.left", "chevron.right", "chevron.up",
    "chevron.down", "circle", "circle.fill", "square", "square.fill", "magnifyingglass",
    "info.circle", "exclamationmark.triangle", "folder", "doc", "star.fill", "trash", "gearshape"};

static void check_names(const char *path) {
    char *text = slurp(path);
    if (!text) { FAIL("NO_FILE %s", path); return; }
    int symbols = 0, excluded = 0;
    char *cur = text;
    for (char *line; (line = next_line(&cur));) {
        if (line[0] == '#' || strncmp(line, "name\t", 5) == 0) continue;
        char *f[4];
        if (fields(line, f, 4) != 4) { FAIL("BAD_ROW %s", line); continue; }
        int idx = trsym_lookup(f[0]);
        if (strcmp(f[2], "symbol") == 0) {
            symbols++;
            if (idx < 0) FAIL("UNRESOLVED %s", f[0]);
        } else if (strncmp(f[2], "excluded:", 9) == 0) {
            excluded++;
            if (idx >= 0) FAIL("EXCLUDED_RESOLVES %s", f[0]);
        } else FAIL("BAD_STATUS %s %s", f[0], f[2]);
    }
    free(text);
    for (size_t i = 0; i < sizeof u10_original / sizeof *u10_original; i++)
        if (trsym_lookup(u10_original[i]) < 0) FAIL("UNRESOLVED %s (U10 original)", u10_original[i]);
    const char *unknown[] = {"", "nosuch.symbol", "Gearshape", "gearshape ", "gearshape.fill.fill"};
    for (size_t i = 0; i < sizeof unknown / sizeof *unknown; i++)
        if (trsym_lookup(unknown[i]) >= 0) FAIL("UNKNOWN_RESOLVES '%s'", unknown[i]);
    if (trsym_lookup(NULL) >= 0) FAIL("UNKNOWN_RESOLVES NULL");
    printf("names: %d symbols resolve, %d excluded return nil, %zu in table\n", symbols, excluded, trsym_count());
}

static void check_vectors(const char *path) {
    char *text = slurp(path);
    if (!text) { FAIL("NO_FILE %s", path); return; }
    int n = 0;
    char *cur = text;
    for (char *line; (line = next_line(&cur));) {
        if (line[0] == '#' || strncmp(line, "name\t", 5) == 0) continue;
        char *f[5];
        if (fields(line, f, 5) != 5) { FAIL("BAD_ROW %s", line); continue; }
        trsym_config base, applied, expect, got;
        if (parse_config(f[4], &expect)) { FAIL("BAD_VECTOR %s", f[0]); continue; }
        n++;
        if (strcmp(f[1], "weight") == 0) {
            trsym_weight w = trsym_weight_from_font_weight(atof(f[2]));
            if (w != expect.weight) FAIL("VECTOR_FAIL %s got w=%s", f[0], trsym_weight_name(w));
            continue;
        }
        if (parse_config(f[2], &base) || parse_config(f[3], &applied)) { FAIL("BAD_VECTOR %s", f[0]); continue; }
        if (strcmp(f[1], "apply") == 0) got = trsym_config_apply(base, applied);
        else if (strcmp(f[1], "resolve") == 0) got = trsym_config_resolve(base);
        else { FAIL("BAD_VECTOR %s op %s", f[0], f[1]); continue; }
        if (!same_config(got, expect))
            FAIL("VECTOR_FAIL %s got pt=%g,w=%s,scale=%d set=%u", f[0], got.point_size,
                 trsym_weight_name(got.weight), got.scale, got.set);
    }
    free(text);
    printf("vectors: %d checked\n", n);
}

static const double sizes[3] = {13, 18, 26};
static const trsym_weight weights[3] = {TRSYM_LIGHT, TRSYM_REGULAR, TRSYM_BOLD};
static const int scales[3] = {TRSYM_SCALE_SMALL, TRSYM_SCALE_MEDIUM, TRSYM_SCALE_LARGE};
static const char *const scale_names[4] = {"?", "small", "medium", "large"};

typedef struct {
    long ink;
    int x0, y0, x1, y1; /* ink bounding box, inclusive; x0 > x1 when empty */
    int size, baseline;
} metrics;

static metrics measure(const trsym_bitmap *b) {
    metrics m = {0, b->width, b->height, -1, -1, b->width, b->baseline};
    for (int y = 0; y < b->height; y++)
        for (int x = 0; x < b->width; x++) {
            unsigned a = b->alpha[y * b->width + x];
            if (!a) continue;
            m.ink += a;
            if (x < m.x0) m.x0 = x;
            if (x > m.x1) m.x1 = x;
            if (y < m.y0) m.y0 = y;
            if (y > m.y1) m.y1 = y;
        }
    return m;
}

static void check_symbol(size_t gi, sha256 *h) {
    const char *name = trsym_name(gi);
    metrics m[3][3][3]; /* size, weight, scale */
    for (int si = 0; si < 3; si++)
        for (int wi = 0; wi < 3; wi++)
            for (int ci = 0; ci < 3; ci++) {
                trsym_bitmap b;
                if (trsym_render(gi, trsym_config_point_size_scale(sizes[si], weights[wi], scales[ci]), 1, &b)) {
                    FAIL("RENDER_FAIL %s", name);
                    return;
                }
                m[si][wi][ci] = measure(&b);
                sha_u32(h, (uint32_t)b.width), sha_u32(h, (uint32_t)b.height), sha_u32(h, (uint32_t)b.baseline);
                sha_update(h, b.alpha, (size_t)b.width * (size_t)b.height);
                trsym_bitmap_free(&b);
                const metrics *q = &m[si][wi][ci];
                if (q->x1 < q->x0) FAIL("EMPTY_GLYPH %s %gpt %s %s", name, sizes[si], trsym_weight_name(weights[wi]), scale_names[scales[ci]]);
                double expect_px = sizes[si] * trsym_scale_factor(scales[ci]);
                if (abs(q->size - (int)lround(expect_px)) > 0) FAIL("SIZE %s %d != %g", name, q->size, expect_px);
                if (q->baseline != (int)lround(q->size * 2.5 / 16) || q->baseline < 1)
                    FAIL("BASELINE %s %gpt %s: %d for %dpx", name, sizes[si], scale_names[scales[ci]], q->baseline, q->size);
            }
    for (int si = 0; si < 3; si++)
        for (int ci = 0; ci < 3; ci++) {
            long l = m[si][0][ci].ink, r = m[si][1][ci].ink, b = m[si][2][ci].ink;
            if (!(l < r && r < b))
                FAIL("STROKE_ORDER %s %gpt %s: light %ld regular %ld bold %ld", name, sizes[si], scale_names[scales[ci]], l, r, b);
        }
    for (int wi = 0; wi < 3; wi++) {
        for (int ci = 0; ci < 3; ci++) {
            for (int si = 0; si + 1 < 3; si++) {
                const metrics *a = &m[si][wi][ci], *c = &m[si + 1][wi][ci];
                int aw = a->x1 - a->x0 + 1, ah = a->y1 - a->y0 + 1, cw = c->x1 - c->x0 + 1, chh = c->y1 - c->y0 + 1;
                double r = sizes[si + 1] / sizes[si];
                if ((cw > chh ? cw : chh) <= (aw > ah ? aw : ah) || fabs(cw - aw * r) > 2 + 0.1 * cw || fabs(chh - ah * r) > 2 + 0.1 * chh)
                    FAIL("BBOX_SCALE %s %s %s %gpt->%gpt: %dx%d -> %dx%d", name, trsym_weight_name(weights[wi]),
                         scale_names[scales[ci]], sizes[si], sizes[si + 1], aw, ah, cw, chh);
                if (c->baseline < a->baseline) FAIL("BASELINE_ORDER %s size", name);
            }
        }
        for (int si = 0; si < 3; si++) {
            long area[3];
            for (int ci = 0; ci < 3; ci++) {
                const metrics *q = &m[si][wi][ci];
                int bw = q->x1 - q->x0 + 1, bh = q->y1 - q->y0 + 1;
                area[ci] = bw > bh ? bw : bh; /* larger extent: thin strokes jitter the other */
                if (ci && q->baseline < m[si][wi][ci - 1].baseline) FAIL("BASELINE_ORDER %s scale", name);
            }
            if (!(area[0] < area[1] && area[1] < area[2]))
                FAIL("BBOX_SCALE %s %gpt %s: extent small %ld medium %ld large %ld", name, sizes[si],
                     trsym_weight_name(weights[wi]), area[0], area[1], area[2]);
        }
    }
    /* Whole weight table, 18 pt medium: ink never drops as weight rises
       (light < regular < bold is strict above; neighbouring steps may tie). */
    long prev = -1;
    for (int w = 0; w < TRSYM_NWEIGHTS; w++) {
        trsym_bitmap b;
        if (trsym_render(gi, trsym_config_point_size(18, (trsym_weight)w), 1, &b)) { FAIL("RENDER_FAIL %s", name); return; }
        long ink = measure(&b).ink;
        trsym_bitmap_free(&b);
        if (ink < prev) FAIL("STROKE_ORDER %s 18pt medium: %s %ld < previous %ld", name, trsym_weight_name((trsym_weight)w), ink, prev);
        prev = ink;
    }
}

static void write_sheet(const char *path) {
    const int cell = 34, cols = 16;
    size_t n = trsym_count();
    int rows = (int)((n + cols - 1) / cols), w = cols * cell, h = rows * cell * 2;
    unsigned char *img = malloc((size_t)w * h);
    memset(img, 255, (size_t)w * h);
    for (size_t i = 0; i < n; i++)
        for (int pass = 0; pass < 2; pass++) {
            trsym_bitmap b;
            if (trsym_render(i, trsym_config_point_size(26, pass ? TRSYM_BOLD : TRSYM_REGULAR), 1, &b)) continue;
            int ox = (int)(i % cols) * cell + 4, oy = (int)(i / cols) * cell * 2 + pass * cell + 4;
            for (int y = 0; y < b.height; y++)
                for (int x = 0; x < b.width; x++) img[(oy + y) * w + ox + x] = (unsigned char)(255 - b.alpha[y * b.width + x]);
            trsym_bitmap_free(&b);
        }
    FILE *f = fopen(path, "wb");
    if (f) {
        fprintf(f, "P5\n%d %d\n255\n", w, h);
        fwrite(img, 1, (size_t)w * h, f);
        fclose(f);
    }
    free(img);
}

int main(int argc, char **argv) {
    if (argc < 4) {
        fprintf(stderr, "usage: check NAMES VECTORS HASHES [--write-hashes] [--sheet OUT.pgm]\n");
        return 2;
    }
    int write = 0;
    const char *sheet = NULL;
    for (int i = 4; i < argc; i++) {
        if (!strcmp(argv[i], "--write-hashes")) write = 1;
        else if (!strcmp(argv[i], "--sheet") && i + 1 < argc) sheet = argv[++i];
    }
    {   /* SHA-256 known answer (FIPS 180-4 example "abc"). */
        sha256 h;
        char hex[65];
        sha_init(&h);
        sha_update(&h, "abc", 3);
        sha_hex(&h, hex);
        if (strcmp(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")) FAIL("SHA256_SELFTEST %s", hex);
    }
    check_names(argv[1]);
    check_vectors(argv[2]);

    /* @2x backing doubles pixels and baseline. */
    trsym_bitmap b1, b2;
    int g = trsym_lookup("gearshape");
    if (g < 0 || trsym_render((size_t)g, trsym_config_point_size(13, TRSYM_REGULAR), 1, &b1) ||
        trsym_render((size_t)g, trsym_config_point_size(13, TRSYM_REGULAR), 2, &b2) || b2.width != 2 * b1.width ||
        abs(b2.baseline - 2 * b1.baseline) > 1)
        FAIL("BACKING gearshape @2x");
    trsym_bitmap_free(&b1), trsym_bitmap_free(&b2);
    trsym_bitmap bad;
    if (trsym_render(0, trsym_config_point_size(0, TRSYM_REGULAR), 1, &bad) == 0) FAIL("ACCEPTS_ZERO_POINT_SIZE");
    if (trsym_render(trsym_count(), trsym_config_point_size(13, TRSYM_REGULAR), 1, &bad) == 0) FAIL("ACCEPTS_BAD_INDEX");

    char *frozen = write ? NULL : slurp(argv[3]);
    if (!write && !frozen) FAIL("NO_FILE %s", argv[3]);
    int mismatches = 0;
    for (size_t i = 0; i < trsym_count(); i++) {
        sha256 h;
        char hex[65], want[256];
        sha_init(&h);
        check_symbol(i, &h);
        sha_hex(&h, hex);
        if (write) {
            if (i == 0)
                printf("# v=0 U10-4 frozen render hashes: SHA-256 over 27 renders per symbol\n"
                       "# (13/18/26 pt x light/regular/bold x small/medium/large, 1x), each as\n"
                       "# LE32 width, height, baseline then width*height alpha bytes. tests/check.c --write-hashes\n"
                       "name\tsha256\n");
            printf("%s\t%s\n", trsym_name(i), hex);
            continue;
        }
        snprintf(want, sizeof want, "\n%s\t%s\n", trsym_name(i), hex);
        if (frozen && !strstr(frozen, want)) {
            FAIL("HASH_MISMATCH %s %s", trsym_name(i), hex);
            mismatches++;
        }
    }
    free(frozen);
    if (sheet) write_sheet(sheet);
    if (!write) printf("renders: %zu symbols x 27 (3 sizes x 3 weights x 3 scales), %d hash mismatches\n", trsym_count(), mismatches);
    if (failures) printf("FAIL: %d failure(s)\n", failures);
    return failures ? 1 : 0;
}
