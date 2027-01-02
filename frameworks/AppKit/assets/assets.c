/*
 * tassets: Assets.car reader (ticket U12). Original C11.
 *
 * Layers:
 *   BOM store   big-endian container: header, block index, named vars, B-trees
 *   CAR blocks  little-endian CARHEADER, KEYFORMAT, APPEARANCEKEYS, FACETKEYS,
 *               RENDITIONS (key = u16 per KEYFORMAT token, value = CSI rendition)
 *   lookup      facet name -> identifier -> best rendition for a query
 *
 * Every read is bounds-checked against the copied input; no input bytes are
 * cast to host structs. Tree walks are bounded by the block count so a cyclic
 * or self-referencing tree fails as TA_ERR_CORRUPT.
 */
#include "assets.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------------------------------------------------------------- hook */

static void default_hook(const char *what) {
    fprintf(stderr, "tassets: unsupported %s\n", what);
}
static ta_unsupported_hook g_hook = default_hook;

void ta_set_unsupported_hook(ta_unsupported_hook hook) {
    g_hook = hook ? hook : default_hook;
}

int ta_unsupported(const char *what) {
    g_hook(what);
    return TA_ERR_UNSUPPORTED;
}

/* ---------------------------------------------------------------- bytes */

static uint32_t be32(const uint8_t *p) {
    return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}
static uint16_t be16(const uint8_t *p) { return (uint16_t)(p[0] << 8 | p[1]); }
static uint32_t le32(const uint8_t *p) {
    return (uint32_t)p[3] << 24 | (uint32_t)p[2] << 16 | (uint32_t)p[1] << 8 | p[0];
}
static uint16_t le16(const uint8_t *p) { return (uint16_t)(p[1] << 8 | p[0]); }
static double led(const uint8_t *p) {
    uint64_t u = (uint64_t)le32(p) | (uint64_t)le32(p + 4) << 32;
    double d;
    memcpy(&d, &u, sizeof d); /* IEEE-754 binary64 on every supported host */
    return d;
}

/* Four-character codes as the u32 the file stores little-endian. */
#define FCC(a, b, c, d) ((uint32_t)(a) << 24 | (uint32_t)(b) << 16 | (uint32_t)(c) << 8 | (uint32_t)(d))

/* ---------------------------------------------------------------- model */

typedef struct facet {
    char name[TA_MAX_NAME + 1];
    uint16_t nattrs;
    uint16_t attr[TA_ATTR_MAX][2]; /* (identifier, value) */
} facet;

typedef struct rendition {
    uint16_t key[TA_MAX_TOKENS];
    uint32_t off, len; /* CSI bytes in the copied store */
} rendition;

typedef struct appearance {
    char name[TA_MAX_NAME + 1];
    uint16_t id;
} appearance;

struct ta_catalog {
    uint8_t *p;
    size_t n;
    uint32_t nblocks, index_off;
    uint32_t rendition_count;
    uint32_t ntokens;
    uint32_t token[TA_MAX_TOKENS];
    facet *facets;
    size_t nfacets;
    rendition *rends;
    size_t nrends;
    appearance *apps;
    size_t napps;
};

/* ---------------------------------------------------------------- BOM */

#define BOM_MAX_BLOCKS (1u << 20)

static int bom_block(const ta_catalog *c, uint32_t id, uint32_t *off, uint32_t *len) {
    if (id == 0 || id >= c->nblocks) return TA_ERR_CORRUPT;
    uint64_t e = (uint64_t)c->index_off + 4 + (uint64_t)id * 8;
    if (e + 8 > c->n) return TA_ERR_CORRUPT;
    uint32_t o = be32(c->p + e), l = be32(c->p + e + 4);
    if ((uint64_t)o + l > c->n) return TA_ERR_CORRUPT;
    *off = o;
    *len = l;
    return TA_OK;
}

static int bom_var(const ta_catalog *c, uint32_t vars_off, uint32_t vars_len,
                   const char *name, uint32_t *id) {
    if ((uint64_t)vars_off + vars_len > c->n || vars_len < 4) return TA_ERR_CORRUPT;
    const uint8_t *v = c->p + vars_off, *end = v + vars_len;
    uint32_t count = be32(v);
    v += 4;
    size_t want = strlen(name);
    for (uint32_t i = 0; i < count; i++) {
        if (end - v < 5) return TA_ERR_CORRUPT;
        uint32_t b = be32(v);
        uint8_t nl = v[4];
        v += 5;
        if (end - v < nl) return TA_ERR_CORRUPT;
        if (nl == want && memcmp(v, name, nl) == 0) {
            *id = b;
            return TA_OK;
        }
        v += nl;
    }
    return TA_ERR_NOT_FOUND;
}

typedef int (*tree_cb)(ta_catalog *c, const uint8_t *k, uint32_t kl,
                       const uint8_t *v, uint32_t vl, uint32_t voff);

/* Walks a BOM tree: descend the first child to a leaf, then follow forward
 * links. Each paths block is visited at most once per walk (bounded by the
 * block count), which turns cycles into TA_ERR_CORRUPT. */
static int bom_tree_walk(ta_catalog *c, uint32_t tree_id, tree_cb cb) {
    uint32_t off, len;
    int e = bom_block(c, tree_id, &off, &len);
    if (e) return e;
    if (len < 21 || memcmp(c->p + off, "tree", 4) != 0) return TA_ERR_CORRUPT;
    if (be32(c->p + off + 4) != 1) return TA_ERR_CORRUPT;
    uint32_t node = be32(c->p + off + 8);
    uint32_t steps = 0;
    for (;;) { /* descend */
        if (++steps > c->nblocks) return TA_ERR_CORRUPT;
        if ((e = bom_block(c, node, &off, &len))) return e;
        if (len < 12) return TA_ERR_CORRUPT;
        uint16_t leaf = be16(c->p + off), cnt = be16(c->p + off + 2);
        if (leaf) break;
        if (cnt == 0 || len < 12 + 8) return TA_ERR_CORRUPT;
        node = be32(c->p + off + 12);
    }
    steps = 0;
    while (node) {
        if (++steps > c->nblocks) return TA_ERR_CORRUPT;
        if ((e = bom_block(c, node, &off, &len))) return e;
        if (len < 12) return TA_ERR_CORRUPT;
        uint16_t leaf = be16(c->p + off), cnt = be16(c->p + off + 2);
        if (!leaf) return TA_ERR_CORRUPT;
        if ((uint64_t)12 + (uint64_t)cnt * 8 > len) return TA_ERR_CORRUPT;
        uint32_t fwd = be32(c->p + off + 4);
        for (uint32_t i = 0; i < cnt; i++) {
            uint32_t vid = be32(c->p + off + 12 + i * 8);
            uint32_t kid = be32(c->p + off + 16 + i * 8);
            uint32_t vo, vl, ko, kl;
            if ((e = bom_block(c, vid, &vo, &vl))) return e;
            if ((e = bom_block(c, kid, &ko, &kl))) return e;
            if ((e = cb(c, c->p + ko, kl, c->p + vo, vl, vo))) return e;
        }
        node = fwd;
    }
    return TA_OK;
}

/* ---------------------------------------------------------------- CAR */

static int copy_name(char *dst, const uint8_t *s, uint32_t n) {
    /* Names are raw bytes without NUL; a NUL inside or overlong is corrupt. */
    if (n == 0 || n > TA_MAX_NAME || memchr(s, 0, n)) return TA_ERR_CORRUPT;
    memcpy(dst, s, n);
    dst[n] = 0;
    return TA_OK;
}

static int on_facet(ta_catalog *c, const uint8_t *k, uint32_t kl,
                    const uint8_t *v, uint32_t vl, uint32_t voff) {
    (void)voff;
    facet *f = realloc(c->facets, (c->nfacets + 1) * sizeof *f);
    if (!f) return TA_ERR_NOMEM;
    c->facets = f;
    f = &c->facets[c->nfacets];
    memset(f, 0, sizeof *f);
    if (copy_name(f->name, k, kl)) return TA_ERR_CORRUPT;
    /* u16 hotspot x, u16 hotspot y, u16 count, count x (u16 id, u16 value) */
    if (vl < 6) return TA_ERR_CORRUPT;
    uint16_t na = le16(v + 4);
    if (na > TA_ATTR_MAX || (uint64_t)6 + (uint64_t)na * 4 > vl) return TA_ERR_CORRUPT;
    f->nattrs = na;
    for (uint16_t i = 0; i < na; i++) {
        f->attr[i][0] = le16(v + 6 + i * 4);
        f->attr[i][1] = le16(v + 8 + i * 4);
    }
    c->nfacets++;
    return TA_OK;
}

static int on_rendition(ta_catalog *c, const uint8_t *k, uint32_t kl,
                        const uint8_t *v, uint32_t vl, uint32_t voff) {
    (void)v;
    if (kl != c->ntokens * 2) return TA_ERR_CORRUPT;
    rendition *r = realloc(c->rends, (c->nrends + 1) * sizeof *r);
    if (!r) return TA_ERR_NOMEM;
    c->rends = r;
    r = &c->rends[c->nrends];
    memset(r, 0, sizeof *r);
    for (uint32_t i = 0; i < c->ntokens; i++) r->key[i] = le16(k + i * 2);
    r->off = voff;
    r->len = vl;
    c->nrends++;
    return TA_OK;
}

static int on_appearance(ta_catalog *c, const uint8_t *k, uint32_t kl,
                         const uint8_t *v, uint32_t vl, uint32_t voff) {
    (void)voff;
    appearance *a = realloc(c->apps, (c->napps + 1) * sizeof *a);
    if (!a) return TA_ERR_NOMEM;
    c->apps = a;
    a = &c->apps[c->napps];
    if (copy_name(a->name, k, kl)) return TA_ERR_CORRUPT;
    if (vl < 2) return TA_ERR_CORRUPT;
    a->id = le16(v);
    c->napps++;
    return TA_OK;
}

ta_catalog *ta_catalog_open(const uint8_t *p, size_t n, int *err) {
    int e = TA_ERR_CORRUPT;
    ta_catalog *c = calloc(1, sizeof *c);
    if (!c) { e = TA_ERR_NOMEM; goto fail; }
    if (n < 32 || n > UINT32_MAX || memcmp(p, "BOMStore", 8) != 0) goto fail;
    c->p = malloc(n);
    if (!c->p) { e = TA_ERR_NOMEM; goto fail; }
    memcpy(c->p, p, n);
    c->n = n;
    if (be32(p + 8) != 1) goto fail;
    c->index_off = be32(p + 16);
    uint32_t index_len = be32(p + 20), vars_off = be32(p + 24), vars_len = be32(p + 28);
    if ((uint64_t)c->index_off + index_len > n || index_len < 4) goto fail;
    c->nblocks = be32(p + c->index_off);
    if (c->nblocks > BOM_MAX_BLOCKS || (uint64_t)4 + (uint64_t)c->nblocks * 8 > index_len) goto fail;

    uint32_t id, off, len;
    /* CARHEADER: 'CTAR', coreui version, storage version, timestamp, rendition count, ... */
    if ((e = bom_var(c, vars_off, vars_len, "CARHEADER", &id))) { if (e > 0) e = TA_ERR_CORRUPT; goto fail; }
    if ((e = bom_block(c, id, &off, &len))) goto fail;
    e = TA_ERR_CORRUPT;
    if (len < 20 || le32(c->p + off) != FCC('C', 'T', 'A', 'R')) goto fail;
    c->rendition_count = le32(c->p + off + 16);

    /* KEYFORMAT: 'kfmt', version, token count, tokens */
    if ((e = bom_var(c, vars_off, vars_len, "KEYFORMAT", &id))) { if (e > 0) e = TA_ERR_CORRUPT; goto fail; }
    if ((e = bom_block(c, id, &off, &len))) goto fail;
    e = TA_ERR_CORRUPT;
    if (len < 12 || le32(c->p + off) != FCC('k', 'f', 'm', 't')) goto fail;
    c->ntokens = le32(c->p + off + 8);
    if (c->ntokens == 0 || c->ntokens > TA_MAX_TOKENS || 12 + c->ntokens * 4 > len) goto fail;
    for (uint32_t i = 0; i < c->ntokens; i++) c->token[i] = le32(c->p + off + 12 + i * 4);

    if ((e = bom_var(c, vars_off, vars_len, "FACETKEYS", &id))) { if (e > 0) e = TA_ERR_CORRUPT; goto fail; }
    if ((e = bom_tree_walk(c, id, on_facet))) goto fail;
    if ((e = bom_var(c, vars_off, vars_len, "RENDITIONS", &id))) { if (e > 0) e = TA_ERR_CORRUPT; goto fail; }
    if ((e = bom_tree_walk(c, id, on_rendition))) goto fail;
    /* APPEARANCEKEYS is absent from catalogs without appearance variants. */
    e = bom_var(c, vars_off, vars_len, "APPEARANCEKEYS", &id);
    if (e == TA_OK) {
        if ((e = bom_tree_walk(c, id, on_appearance))) goto fail;
    } else if (e != TA_ERR_NOT_FOUND) {
        goto fail;
    }
    if (err) *err = TA_OK;
    return c;
fail:
    if (err) *err = e;
    ta_catalog_close(c);
    return NULL;
}

void ta_catalog_close(ta_catalog *c) {
    if (!c) return;
    free(c->p);
    free(c->facets);
    free(c->rends);
    free(c->apps);
    free(c);
}

uint32_t ta_catalog_rendition_count(const ta_catalog *c) { return c->rendition_count; }
size_t ta_catalog_facet_count(const ta_catalog *c) { return c->nfacets; }
const char *ta_catalog_facet_name(const ta_catalog *c, size_t i) {
    return i < c->nfacets ? c->facets[i].name : NULL;
}

int ta_appearance_id(const ta_catalog *c, const char *name) {
    for (size_t i = 0; i < c->napps; i++)
        if (strcmp(c->apps[i].name, name) == 0) return c->apps[i].id;
    return -1;
}

/* ---------------------------------------------------------------- lookup */

static int token_index(const ta_catalog *c, uint32_t attr) {
    for (uint32_t i = 0; i < c->ntokens; i++)
        if (c->token[i] == attr) return (int)i;
    return -1;
}

static uint16_t key_attr(const ta_catalog *c, const rendition *r, uint32_t attr) {
    int i = token_index(c, attr);
    return i < 0 ? 0 : r->key[i];
}

/* Appearance fallback chain, most specific first, ending with 0 (the
 * unspecified/light rendition). Hypothesis pending reference capture:
 * high-contrast falls back to its base appearance, vibrant to its base. */
#define MAX_CHAIN 4
static size_t appearance_chain(const ta_catalog *c, const char *name, int chain[MAX_CHAIN]) {
    static const char *const fallback[][2] = {
        {"NSAppearanceNameAccessibilityHighContrastDarkAqua", "NSAppearanceNameDarkAqua"},
        {"NSAppearanceNameAccessibilityHighContrastVibrantDark", "NSAppearanceNameDarkAqua"},
        {"NSAppearanceNameVibrantDark", "NSAppearanceNameDarkAqua"},
        {"NSAppearanceNameAccessibilityHighContrastAqua", "NSAppearanceNameAqua"},
        {"NSAppearanceNameAccessibilityHighContrastVibrantLight", "NSAppearanceNameAqua"},
        {"NSAppearanceNameVibrantLight", "NSAppearanceNameAqua"},
    };
    size_t k = 0;
    const char *cur = name;
    while (cur && k < MAX_CHAIN - 1) {
        int id = ta_appearance_id(c, cur);
        if (id > 0) chain[k++] = id;
        const char *next = NULL;
        for (size_t i = 0; i < sizeof fallback / sizeof fallback[0]; i++)
            if (strcmp(fallback[i][0], cur) == 0) next = fallback[i][1];
        cur = next;
    }
    chain[k++] = 0;
    return k;
}

/* Attributes the query or facet decides; every other key attribute must be
 * 0 (unspecified) or the rendition is ranked after those that are. */
static int is_selector(uint32_t attr) {
    switch (attr) {
    case TA_ATTR_APPEARANCE: case TA_ATTR_SCALE: case TA_ATTR_IDIOM:
    case TA_ATTR_GAMUT: case TA_ATTR_DEPLOYMENT: case TA_ATTR_IDENTIFIER:
    case TA_ATTR_ELEMENT: case TA_ATTR_PART:
        return 1;
    default:
        return 0;
    }
}

static const facet *find_facet(const ta_catalog *c, const char *name) {
    for (size_t i = 0; i < c->nfacets; i++)
        if (strcmp(c->facets[i].name, name) == 0) return &c->facets[i];
    return NULL;
}

/* Lexicographic rank; lower is better. Returns 0 if the rendition is not a
 * candidate. Order: appearance, idiom, gamut, scale, stray attributes. */
static int rank(const ta_catalog *c, const facet *f, const rendition *r,
                const ta_query *q, const int *chain, size_t nchain, uint64_t *out) {
    for (uint16_t i = 0; i < f->nattrs; i++) {
        int t = token_index(c, f->attr[i][0]);
        if (t >= 0 && r->key[t] != f->attr[i][1]) return 0;
    }
    uint16_t a = key_attr(c, r, TA_ATTR_APPEARANCE);
    uint64_t ra = nchain;
    for (size_t i = 0; i < nchain; i++)
        if (chain[i] == a) { ra = i; break; }
    if (ra == nchain) return 0;

    uint16_t id = key_attr(c, r, TA_ATTR_IDIOM);
    uint64_t ri = id == q->idiom ? 0 : id == 0 ? 1 : 2;
    if (ri == 2) return 0;

    uint16_t g = key_attr(c, r, TA_ATTR_GAMUT);
    uint64_t rg = g == q->gamut ? 0 : g == 0 ? 1 : 2;
    if (rg == 2) return 0;

    /* Scale: exact, else the nearest larger, else the nearest smaller; a
     * scale-0 (any) rendition after all sized ones. q->scale 0: largest. */
    uint16_t s = key_attr(c, r, TA_ATTR_SCALE);
    uint64_t rs;
    if (q->scale == 0) rs = s == 0 ? 0xffff : 0x8000 - s;
    else if (s == q->scale) rs = 0;
    else if (s == 0) rs = 0xffff;
    else if (s > q->scale) rs = (uint64_t)(s - q->scale);
    else rs = 0x100 + (uint64_t)(q->scale - s);

    uint64_t stray = 0;
    for (uint32_t i = 0; i < c->ntokens; i++)
        if (!is_selector(c->token[i]) && r->key[i] != 0) stray++;
    if (stray > 0xff) stray = 0xff;

    *out = ra << 48 | ri << 40 | rg << 32 | rs << 8 | stray;
    return 1;
}

static int best_rendition(const ta_catalog *c, const char *name, const ta_query *q,
                          const rendition **out, uint16_t *app) {
    static const ta_query def = {0};
    if (!q) q = &def;
    const facet *f = find_facet(c, name);
    if (!f) return TA_ERR_NOT_FOUND;
    int chain[MAX_CHAIN];
    size_t nchain = appearance_chain(c, q->appearance, chain);
    const rendition *best = NULL;
    uint64_t best_rank = UINT64_MAX;
    for (size_t i = 0; i < c->nrends; i++) {
        uint64_t rk;
        if (rank(c, f, &c->rends[i], q, chain, nchain, &rk) && rk < best_rank) {
            best_rank = rk;
            best = &c->rends[i];
        }
    }
    if (!best) return TA_ERR_NOT_FOUND;
    *out = best;
    *app = key_attr(c, best, TA_ATTR_APPEARANCE);
    return TA_OK;
}

/* CSI header (little-endian, 184 bytes):
 *   0 'CTSI'  4 version  8 flags  12 width  16 height  20 scale*100
 *  24 pixel format  28 colour space (low 4 bits)  32 modtime  36 layout u16
 *  38 u16  40 name[128]  168 TLV length  172 bitmap count  176 reserved
 * 180 payload length  184 TLV  then payload. */
#define CSI_HDR 184

typedef struct csi {
    uint32_t width, height, scale100, pixfmt, layout, nbitmaps;
    const uint8_t *tlv, *payload;
    uint32_t tlv_len, payload_len;
    char name[TA_MAX_NAME + 1];
} csi;

enum { LAYOUT_COLOR = 1009 };

static int parse_csi(const ta_catalog *c, const rendition *r, csi *s) {
    const uint8_t *p = c->p + r->off;
    if (r->len < CSI_HDR || le32(p) != FCC('C', 'T', 'S', 'I')) return TA_ERR_CORRUPT;
    if (le32(p + 4) != 1) return ta_unsupported("car_csi_version");
    s->width = le32(p + 12);
    s->height = le32(p + 16);
    s->scale100 = le32(p + 20);
    s->pixfmt = le32(p + 24);
    s->layout = le16(p + 36);
    memset(s->name, 0, sizeof s->name);
    memcpy(s->name, p + 40, TA_MAX_NAME); /* NUL-padded; may fill all 128 */
    s->tlv_len = le32(p + 168);
    s->nbitmaps = le32(p + 172);
    s->payload_len = le32(p + 180);
    if ((uint64_t)CSI_HDR + s->tlv_len + s->payload_len > r->len) return TA_ERR_CORRUPT;
    s->tlv = p + CSI_HDR;
    s->payload = s->tlv + s->tlv_len;
    return TA_OK;
}

/* TLV: u32 tag, u32 length, bytes. Returns the value or NULL. */
static const uint8_t *tlv_find(const csi *s, uint32_t tag, uint32_t *len) {
    const uint8_t *p = s->tlv, *end = s->tlv + s->tlv_len;
    while (end - p >= 8) {
        uint32_t t = le32(p), l = le32(p + 4);
        p += 8;
        if ((uint64_t)l > (uint64_t)(end - p)) return NULL;
        if (t == tag) { *len = l; return p; }
        p += l;
    }
    return NULL;
}

enum { TLV_BYTES_PER_ROW = 1007 };

int ta_color_named(const ta_catalog *c, const char *name, const ta_query *q, ta_color *out) {
    const rendition *r;
    uint16_t app;
    int e = best_rendition(c, name, q, &r, &app);
    if (e) return e;
    csi s;
    if ((e = parse_csi(c, r, &s))) return e;
    if (s.layout != LAYOUT_COLOR) return TA_ERR_WRONG_KIND;
    /* 'COLR', version, flags (colour space id in the low 8 bits), count, f64[count] */
    const uint8_t *p = s.payload;
    if (s.payload_len < 16 || le32(p) != FCC('C', 'O', 'L', 'R')) return TA_ERR_CORRUPT;
    if (le32(p + 4) != 1) return ta_unsupported("car_color_version");
    uint32_t nc = le32(p + 12);
    if (nc == 0 || nc > 5) return TA_ERR_CORRUPT;
    if ((uint64_t)16 + (uint64_t)nc * 8 > s.payload_len) return TA_ERR_CORRUPT;
    memset(out, 0, sizeof *out);
    out->colorspace = le32(p + 8) & 0xff;
    out->ncomponents = nc;
    for (uint32_t i = 0; i < nc; i++) out->components[i] = led(p + 16 + i * 8);
    out->appearance = app;
    return TA_OK;
}

static int unsupported_fmt(const char *prefix, uint32_t v) {
    char tok[33];
    snprintf(tok, sizeof tok, "%s%x", prefix, v);
    return ta_unsupported(tok);
}

int ta_image_named(const ta_catalog *c, const char *name, const ta_query *q, ta_image *out) {
    const rendition *r;
    uint16_t app;
    memset(out, 0, sizeof *out);
    int e = best_rendition(c, name, q, &r, &app);
    if (e) return e;
    csi s;
    if ((e = parse_csi(c, r, &s))) return e;
    if (s.layout == LAYOUT_COLOR) return TA_ERR_WRONG_KIND;
    /* One-part images only in this slice (layouts 10-12). */
    if (s.layout < 10 || s.layout > 12) return unsupported_fmt("car_layout_", s.layout);
    if (s.pixfmt != FCC('A', 'R', 'G', 'B')) return unsupported_fmt("car_pixfmt_", s.pixfmt);
    if (s.nbitmaps != 1) return unsupported_fmt("car_bitmaps_", s.nbitmaps);
    if (s.width == 0 || s.height == 0 || s.width > 16384 || s.height > 16384) return TA_ERR_CORRUPT;
    uint64_t row = (uint64_t)s.width * 4, bpr = row;
    uint32_t tl;
    const uint8_t *t = tlv_find(&s, TLV_BYTES_PER_ROW, &tl);
    if (t) {
        if (tl < 4) return TA_ERR_CORRUPT;
        bpr = le32(t);
        if (bpr < row) return TA_ERR_CORRUPT;
    }
    /* 'CELM', flags, compression, length, data */
    const uint8_t *p = s.payload;
    if (s.payload_len < 16 || le32(p) != FCC('C', 'E', 'L', 'M')) return TA_ERR_CORRUPT;
    uint32_t comp = le32(p + 8), dl = le32(p + 12);
    if ((uint64_t)16 + dl > s.payload_len) return TA_ERR_CORRUPT;
    if (comp != 0) return unsupported_fmt("car_compress_", comp);
    if ((uint64_t)bpr * (s.height - 1) + row > dl) return TA_ERR_CORRUPT;
    out->bgra = malloc((size_t)(row * s.height));
    if (!out->bgra) return TA_ERR_NOMEM;
    for (uint32_t y = 0; y < s.height; y++)
        memcpy(out->bgra + y * row, p + 16 + y * bpr, (size_t)row);
    out->width = s.width;
    out->height = s.height;
    out->scale = (uint16_t)(s.scale100 / 100);
    out->appearance = app;
    memcpy(out->rendition_name, s.name, sizeof out->rendition_name);
    return TA_OK;
}

void ta_image_free(ta_image *img) {
    if (!img) return;
    free(img->bgra);
    img->bgra = NULL;
}
